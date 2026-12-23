// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Pumpkin-backed exact finite-domain CP orchestration.

use constraint_solver_core::{
    BackendCapabilities, BackendDiagnosticCause, BackendDiagnosticPhase, BackendEvidence,
    BackendSlot, ConstraintBackend, CpModel, CpSolveBudget, CpSolveReport, CpSolveStatus,
    ModelSupportReport,
};
use pumpkin_conflict_resolvers::resolvers::ResolutionResolver;
use pumpkin_core::{
    DefaultBrancher,
    optimisation::{OptimisationDirection, linear_sat_unsat::LinearSatUnsat},
    results::{OptimisationResult, SatisfactionResult},
    termination::TerminationCondition,
    variables::DomainId,
};

use crate::exact_report::{solved_report, terminal_report, unsupported_report};
use crate::exact_translate::{PumpkinModel, assignment_from_solution};
use crate::runtime::{ContinueOptimisation, TranslationFailure, termination_from_budget};
use crate::{BACKEND_NAME, capabilities};

/// Constraint backend implemented with the Pumpkin CP/SAT solver.
#[derive(Clone, Debug, Default)]
pub struct PumpkinBackend;

impl ConstraintBackend for PumpkinBackend {
    fn backend_name(&self) -> &'static str {
        BACKEND_NAME
    }

    fn backend_slot(&self) -> BackendSlot {
        crate::candidate_selection::BACKEND_SLOT
    }

    fn capabilities(&self) -> BackendCapabilities {
        capabilities::pumpkin_exact_capabilities(self.backend_name())
    }

    fn support_report(&self, model: &CpModel, budget: CpSolveBudget) -> ModelSupportReport {
        let capabilities = self.capabilities();
        self.support_report_with_capabilities(model, budget, &capabilities)
    }

    fn support_report_with_capabilities(
        &self,
        model: &CpModel,
        budget: CpSolveBudget,
        capabilities: &BackendCapabilities,
    ) -> ModelSupportReport {
        capabilities::pumpkin_exact_support_report(self.backend_name(), capabilities, model, budget)
    }

    fn solve(&self, model: &CpModel, budget: CpSolveBudget) -> CpSolveReport {
        let translated = match PumpkinModel::translate(model) {
            Ok(translated) => translated,
            Err(TranslationFailure::Unsupported(reason)) => {
                return unsupported_report(model, reason);
            }
            Err(TranslationFailure::CandidateSelection(cause)) => {
                return unsupported_report(model, cause.to_string());
            }
            Err(TranslationFailure::Infeasible(_reason)) => {
                return terminal_report(
                    model,
                    CpSolveStatus::Infeasible,
                    vec![BackendEvidence::backend_diagnostic(
                        crate::candidate_selection::BACKEND_SLOT,
                        BackendDiagnosticCause::TranslationInfeasible {
                            phase: BackendDiagnosticPhase::ExactTranslation,
                        },
                    )],
                );
            }
        };
        solve_translated_model(model, budget, translated)
    }

    fn solve_validated(&self, model: &CpModel, budget: CpSolveBudget) -> CpSolveReport {
        let translated = match PumpkinModel::translate_validated(model) {
            Ok(translated) => translated,
            Err(TranslationFailure::Unsupported(reason)) => {
                return unsupported_report(model, reason);
            }
            Err(TranslationFailure::CandidateSelection(cause)) => {
                return unsupported_report(model, cause.to_string());
            }
            Err(TranslationFailure::Infeasible(_reason)) => {
                return terminal_report(
                    model,
                    CpSolveStatus::Infeasible,
                    vec![BackendEvidence::backend_diagnostic(
                        crate::candidate_selection::BACKEND_SLOT,
                        BackendDiagnosticCause::TranslationInfeasible {
                            phase: BackendDiagnosticPhase::ExactTranslation,
                        },
                    )],
                );
            }
        };
        solve_translated_model(model, budget, translated)
    }
}

fn solve_translated_model(
    model: &CpModel,
    budget: CpSolveBudget,
    mut translated: PumpkinModel,
) -> CpSolveReport {
    let mut termination = match termination_from_budget(BACKEND_NAME, budget) {
        Ok(termination) => termination,
        Err(reason) => return unsupported_report(model, reason),
    };
    let mut brancher = translated.solver.default_brancher();
    let mut resolver = ResolutionResolver::default();

    if let Some(objective) = translated.objective {
        let optimisation = LinearSatUnsat::new(
            OptimisationDirection::Minimise,
            objective,
            ContinueOptimisation,
        );
        return solve_optimisation(
            model,
            translated,
            &mut brancher,
            &mut termination,
            &mut resolver,
            optimisation,
        );
    }

    match translated
        .solver
        .satisfy(&mut brancher, &mut termination, &mut resolver)
    {
        SatisfactionResult::Satisfiable(solution) => {
            let assignment = match assignment_from_solution(
                solution.solution(),
                &translated.variables,
                &translated.domain_encodings,
            ) {
                Ok(assignment) => assignment,
                Err(TranslationFailure::Unsupported(reason)) => {
                    return unsupported_report(model, reason);
                }
                Err(TranslationFailure::CandidateSelection(cause)) => {
                    return unsupported_report(model, cause.to_string());
                }
                Err(TranslationFailure::Infeasible(_reason)) => {
                    return terminal_report(
                        model,
                        CpSolveStatus::Infeasible,
                        vec![BackendEvidence::backend_diagnostic(
                            crate::candidate_selection::BACKEND_SLOT,
                            BackendDiagnosticCause::AssignmentUnsupported {
                                phase: BackendDiagnosticPhase::ExactAssignment,
                            },
                        )],
                    );
                }
            };
            solved_report(
                model,
                CpSolveStatus::Optimal,
                assignment,
                translated.evidence,
            )
        }
        SatisfactionResult::Unsatisfiable(_, _, _) => {
            terminal_report(model, CpSolveStatus::Infeasible, translated.evidence)
        }
        SatisfactionResult::Unknown(_, _, _) => {
            terminal_report(model, CpSolveStatus::Unknown, translated.evidence)
        }
    }
}

fn solve_optimisation(
    model: &CpModel,
    mut translated: PumpkinModel,
    brancher: &mut DefaultBrancher,
    termination: &mut Box<dyn TerminationCondition>,
    resolver: &mut ResolutionResolver,
    optimisation: LinearSatUnsat<DomainId, ContinueOptimisation>,
) -> CpSolveReport {
    match translated
        .solver
        .optimise(brancher, termination, resolver, optimisation)
    {
        OptimisationResult::Optimal(solution) => {
            let assignment = match assignment_from_solution(
                solution,
                &translated.variables,
                &translated.domain_encodings,
            ) {
                Ok(assignment) => assignment,
                Err(TranslationFailure::Unsupported(reason)) => {
                    return unsupported_report(model, reason);
                }
                Err(TranslationFailure::CandidateSelection(cause)) => {
                    return unsupported_report(model, cause.to_string());
                }
                Err(TranslationFailure::Infeasible(_reason)) => {
                    return terminal_report(
                        model,
                        CpSolveStatus::Infeasible,
                        vec![BackendEvidence::backend_diagnostic(
                            crate::candidate_selection::BACKEND_SLOT,
                            BackendDiagnosticCause::TranslationInfeasible {
                                phase: BackendDiagnosticPhase::ExactAssignment,
                            },
                        )],
                    );
                }
            };
            solved_report(
                model,
                CpSolveStatus::Optimal,
                assignment,
                translated.evidence,
            )
        }
        OptimisationResult::Satisfiable(solution) | OptimisationResult::Stopped(solution, ()) => {
            let assignment = match assignment_from_solution(
                solution,
                &translated.variables,
                &translated.domain_encodings,
            ) {
                Ok(assignment) => assignment,
                Err(TranslationFailure::Unsupported(reason)) => {
                    return unsupported_report(model, reason);
                }
                Err(TranslationFailure::CandidateSelection(cause)) => {
                    return unsupported_report(model, cause.to_string());
                }
                Err(TranslationFailure::Infeasible(_reason)) => {
                    return terminal_report(
                        model,
                        CpSolveStatus::Infeasible,
                        vec![BackendEvidence::backend_diagnostic(
                            crate::candidate_selection::BACKEND_SLOT,
                            BackendDiagnosticCause::AssignmentUnsupported {
                                phase: BackendDiagnosticPhase::ExactAssignment,
                            },
                        )],
                    );
                }
            };
            solved_report(
                model,
                CpSolveStatus::Feasible,
                assignment,
                translated.evidence,
            )
        }
        OptimisationResult::Unsatisfiable => {
            terminal_report(model, CpSolveStatus::Infeasible, translated.evidence)
        }
        OptimisationResult::Unknown => {
            terminal_report(model, CpSolveStatus::Unknown, translated.evidence)
        }
    }
}
