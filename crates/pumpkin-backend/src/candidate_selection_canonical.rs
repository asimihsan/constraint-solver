// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exact public-ID tie canonicalization for Pumpkin candidate selection.

use constraint_solver_core::{
    BackendDiagnosticCause, BackendDiagnosticPhase, BackendEvidence,
    CandidateSelectionCanonicalizationState, CandidateSelectionOutcome, CandidateSelectionStatus,
    CpSolveBudget,
};
use pumpkin_conflict_resolvers::resolvers::ResolutionResolver;
use pumpkin_constraints::equals;
use pumpkin_core::{
    DefaultBrancher, Solver,
    optimisation::{OptimisationDirection, linear_sat_unsat::LinearSatUnsat},
    results::{OptimisationResult, ProblemSolution, SatisfactionResult},
    termination::TerminationCondition,
    variables::DomainId,
};

use crate::runtime::{ContinueOptimisation, TranslationFailure, post, termination_from_budget};

use super::{
    BACKEND_NAME, BACKEND_SLOT, CandidateSolveContext,
    canonical_rank::canonical_rank_variables,
    encoding::{
        ChoiceVariables, assignment_from_solution, solved_report, terminal_report,
        unsupported_report,
    },
};

#[derive(bon::Builder)]
pub(in crate::candidate_selection) struct CanonicalSolve<'session, 'problem> {
    context: CandidateSolveContext<'problem>,
    effective_budget: CpSolveBudget,
    solver: &'session mut Solver,
    choices: &'session ChoiceVariables,
    objective: Option<DomainId>,
    base_evidence: &'session [BackendEvidence],
    brancher: &'session mut DefaultBrancher,
    resolver: &'session mut ResolutionResolver,
    #[builder(default)]
    semantic_subsolves: usize,
    #[builder(default)]
    tie_break_subsolves: usize,
}

enum PrimaryOutcome {
    Optimal(i32),
    Infeasible,
    Incomplete,
}

enum EmptyOutcome {
    Solved(super::encoding::DecodedCandidateSelectionSolution),
    Infeasible,
    Unknown,
    DecodeFailure(TranslationFailure),
}

impl CanonicalSolve<'_, '_> {
    pub(in crate::candidate_selection) fn solve(mut self) -> CandidateSelectionOutcome {
        // One termination for the whole selection call, not one per subsolve.
        // `SearchCycleLimit` counts down monotonically and never resets, so
        // reusing it makes the primary solve and every tie-break level draw on
        // a single authorised budget. Building it per subsolve granted each one
        // the full limit, so a call with N ranked items spent (1+N)x what the
        // caller authorised -- an overspend that scaled with diagram size.
        let mut termination = match termination_from_budget(BACKEND_NAME, self.effective_budget) {
            Ok(termination) => termination,
            Err(_reason) => {
                return unsupported_report(
                    self.context,
                    constraint_solver_core::CandidateSelectionTerminalCause::UnsupportedBudget {
                        budget: self.context.budget(),
                    },
                );
            }
        };
        let ranks = canonical_rank_variables(self.context.index(), self.choices);
        if let Some(objective) = self.objective {
            let optimum = match self.optimize_primary(objective, &mut termination) {
                PrimaryOutcome::Optimal(optimum) => optimum,
                PrimaryOutcome::Infeasible => {
                    return self.terminal(
                        CandidateSelectionStatus::Infeasible,
                        self.base_evidence.to_vec(),
                    );
                }
                PrimaryOutcome::Incomplete => {
                    return self.incomplete(
                        CandidateSelectionCanonicalizationState::PrimaryIncomplete,
                        0,
                        ranks.len(),
                    );
                }
            };
            if let Err(failure) = self.fix(objective, optimum, "candidate-primary-optimum") {
                return self.inconsistent(failure, 0, ranks.len());
            }
        }

        if ranks.is_empty() {
            return self.solve_empty_assignment(&mut termination);
        }

        for (level, rank) in ranks.iter().copied().enumerate() {
            self.tie_break_subsolves = self.tie_break_subsolves.saturating_add(1);
            let result = self.solver.optimise(
                self.brancher,
                &mut termination,
                self.resolver,
                LinearSatUnsat::new(OptimisationDirection::Minimise, rank, ContinueOptimisation),
            );
            let is_last = level + 1 == ranks.len();
            let optimum = match result {
                OptimisationResult::Optimal(solution) if is_last => {
                    return self.complete(solution, ranks.len());
                }
                OptimisationResult::Optimal(solution) => solution.get_integer_value(rank),
                OptimisationResult::Satisfiable(_)
                | OptimisationResult::Stopped(_, ())
                | OptimisationResult::Unknown => {
                    return self.incomplete(
                        CandidateSelectionCanonicalizationState::TieBreakIncomplete,
                        level,
                        ranks.len(),
                    );
                }
                OptimisationResult::Unsatisfiable => {
                    if self.objective.is_none() && level == 0 {
                        return self.terminal(
                            CandidateSelectionStatus::Infeasible,
                            self.base_evidence.to_vec(),
                        );
                    }
                    return self.inconsistent(
                        TranslationFailure::infeasible(format!(
                            "canonical tie-break level {level} became infeasible after a proven prefix"
                        )),
                        level,
                        ranks.len(),
                    );
                }
            };
            if let Err(failure) = self.fix(rank, optimum, "candidate-canonical-rank-optimum") {
                return self.inconsistent(failure, level + 1, ranks.len());
            }
        }
        self.inconsistent(
            TranslationFailure::unsupported("canonical rank loop ended without a final solution"),
            ranks.len(),
            ranks.len(),
        )
    }

    fn optimize_primary(
        &mut self,
        objective: DomainId,
        termination: &mut Box<dyn TerminationCondition>,
    ) -> PrimaryOutcome {
        self.semantic_subsolves = self.semantic_subsolves.saturating_add(1);
        match self.solver.optimise(
            self.brancher,
            termination,
            self.resolver,
            LinearSatUnsat::new(
                OptimisationDirection::Minimise,
                objective,
                ContinueOptimisation,
            ),
        ) {
            OptimisationResult::Optimal(solution) => {
                PrimaryOutcome::Optimal(solution.get_integer_value(objective))
            }
            OptimisationResult::Unsatisfiable => PrimaryOutcome::Infeasible,
            OptimisationResult::Satisfiable(_)
            | OptimisationResult::Stopped(_, ())
            | OptimisationResult::Unknown => PrimaryOutcome::Incomplete,
        }
    }

    fn fix(
        &mut self,
        variable: DomainId,
        value: i32,
        label: &str,
    ) -> Result<(), TranslationFailure> {
        let tag = self.solver.new_constraint_tag();
        post(self.solver, equals([variable], value, tag), label)
    }

    fn complete(
        &self,
        solution: impl ProblemSolution,
        total_levels: usize,
    ) -> CandidateSelectionOutcome {
        let evidence = self.evidence(
            CandidateSelectionCanonicalizationState::Complete,
            total_levels,
            total_levels,
        );
        match assignment_from_solution(solution, self.choices, self.context.index()) {
            Ok(decoded) => solved_report(
                self.context,
                CandidateSelectionStatus::Optimal,
                decoded.assignment,
                &decoded.selected,
                evidence,
            ),
            Err(failure) => self.inconsistent(failure, total_levels, total_levels),
        }
    }

    fn solve_empty_assignment(
        &mut self,
        termination: &mut Box<dyn TerminationCondition>,
    ) -> CandidateSelectionOutcome {
        let outcome = match self
            .solver
            .satisfy(self.brancher, termination, self.resolver)
        {
            SatisfactionResult::Satisfiable(result) => {
                match assignment_from_solution(
                    result.solution(),
                    self.choices,
                    self.context.index(),
                ) {
                    Ok(decoded) => EmptyOutcome::Solved(decoded),
                    Err(failure) => EmptyOutcome::DecodeFailure(failure),
                }
            }
            SatisfactionResult::Unsatisfiable(_, _, _) => EmptyOutcome::Infeasible,
            SatisfactionResult::Unknown(_, _, _) => EmptyOutcome::Unknown,
        };
        match outcome {
            EmptyOutcome::Solved(decoded) => solved_report(
                self.context,
                CandidateSelectionStatus::Optimal,
                decoded.assignment,
                &decoded.selected,
                self.evidence(CandidateSelectionCanonicalizationState::Complete, 0, 0),
            ),
            EmptyOutcome::Infeasible => self.terminal(
                CandidateSelectionStatus::Infeasible,
                self.base_evidence.to_vec(),
            ),
            EmptyOutcome::Unknown => self.incomplete(
                CandidateSelectionCanonicalizationState::TieBreakIncomplete,
                0,
                0,
            ),
            EmptyOutcome::DecodeFailure(failure) => self.inconsistent(failure, 0, 0),
        }
    }

    fn incomplete(
        &self,
        state: CandidateSelectionCanonicalizationState,
        completed_levels: usize,
        total_levels: usize,
    ) -> CandidateSelectionOutcome {
        self.terminal(
            CandidateSelectionStatus::Unknown,
            self.evidence(state, completed_levels, total_levels),
        )
    }

    fn inconsistent(
        &self,
        failure: TranslationFailure,
        completed_levels: usize,
        total_levels: usize,
    ) -> CandidateSelectionOutcome {
        let cause = match failure {
            TranslationFailure::Unsupported(_) => BackendDiagnosticCause::TranslationUnsupported {
                phase: BackendDiagnosticPhase::CandidateSelectionCanonicalization,
            },
            TranslationFailure::Infeasible(_) => BackendDiagnosticCause::TranslationInfeasible {
                phase: BackendDiagnosticPhase::CandidateSelectionCanonicalization,
            },
            TranslationFailure::CandidateSelection(cause) => {
                return unsupported_report(self.context, cause);
            }
        };
        let mut evidence = self.evidence(
            CandidateSelectionCanonicalizationState::BackendInconsistent,
            completed_levels,
            total_levels,
        );
        evidence.push(BackendEvidence::backend_diagnostic(BACKEND_SLOT, cause));
        let common =
            super::encoding::common_evidence(self.context, &CandidateSelectionStatus::Unknown)
                .into_backend_failed();
        CandidateSelectionOutcome::unknown_without_solution_from_common()
            .problem(self.context.index().problem().name.as_str())
            .common(common)
            .residual_evidence(
                constraint_solver_core::CandidateSelectionResidualEvidence::from_events(evidence),
            )
            .call()
    }

    fn terminal(
        &self,
        status: CandidateSelectionStatus,
        evidence: Vec<BackendEvidence>,
    ) -> CandidateSelectionOutcome {
        terminal_report(self.context, status, evidence)
    }

    fn evidence(
        &self,
        state: CandidateSelectionCanonicalizationState,
        completed_levels: usize,
        total_levels: usize,
    ) -> Vec<BackendEvidence> {
        let mut evidence = self.base_evidence.to_vec();
        evidence.push(BackendEvidence::CandidateSelectionCanonicalization {
            backend: BACKEND_SLOT,
            state,
            completed_levels,
            total_levels,
            semantic_subsolves: self.semantic_subsolves,
            tie_break_subsolves: self.tie_break_subsolves,
        });
        evidence
    }
}
