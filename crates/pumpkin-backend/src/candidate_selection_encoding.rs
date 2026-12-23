// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0
#![allow(
    clippy::field_scoped_visibility_modifiers,
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "rustfmt rewrites pub(in crate) to pub(crate), while plain pub would leak private-module helpers"
)]

use constraint_solver_core::{
    BackendEncodingKind, BackendEncodingMetric, BackendEvidence, CandidateSelectionAssignment,
    CandidateSelectionAssignmentsDisposition, CandidateSelectionCommonEvidence,
    CandidateSelectionNonEmptySolutions, CandidateSelectionOutcome,
    CandidateSelectionResidualEvidence, CandidateSelectionSearchTermination,
    CandidateSelectionStatus, CandidateSelectionTerminalCause,
    CandidateSelectionTerminationDisposition, CpSolveBudget, ExhaustedSearchCycleLimit,
    candidate_selection::backend_index::{CandidateKey, CandidateSelectionIndex, ItemKey},
};
use pumpkin_constraints::negative_table;
use pumpkin_core::{
    Solver,
    {results::ProblemSolution, variables::DomainId},
};

use crate::runtime::{TranslationFailure, new_solver, post};

use super::{BACKEND_SLOT, CandidateSolveContext, canonical_rank::add_canonical_rank_variable};
use objective_encoding::{CostObjective, add_cost_objective};

#[path = "candidate_selection_encoding_objective.rs"]
mod objective_encoding;

/// Per-item choice variables stored densely at `ItemKey::index()`; the vector
/// is total because `add_choice_variables` visits every item in ordinal order.
pub(in crate::candidate_selection) type ChoiceVariables = Vec<ChoiceVariable>;

#[derive(Debug)]
pub(in crate::candidate_selection) struct PumpkinSelectionModel {
    solver: Solver,
    choices: ChoiceVariables,
    objective: Option<DomainId>,
    evidence: Vec<BackendEvidence>,
}

#[derive(Debug)]
pub(in crate::candidate_selection) struct PumpkinSelectionModelParts {
    pub(in crate::candidate_selection) solver: Solver,
    pub(in crate::candidate_selection) choices: ChoiceVariables,
    pub(in crate::candidate_selection) objective: Option<DomainId>,
    pub(in crate::candidate_selection) evidence: Vec<BackendEvidence>,
}

impl PumpkinSelectionModel {
    pub(in crate::candidate_selection) fn translate(
        index: &CandidateSelectionIndex,
    ) -> Result<Self, TranslationFailure> {
        let mut solver = new_solver();
        let choices = add_choice_variables(&mut solver, index)?;
        add_conflicts(&mut solver, index, &choices)?;
        let CostObjective { objective, fit } = add_cost_objective(&mut solver, index, &choices)?;
        let stats = index.stats();
        let evidence = vec![
            BackendEvidence::EncodingMetric {
                backend: BACKEND_SLOT,
                metric: BackendEncodingMetric::Items,
                count: stats.item_count,
            },
            BackendEvidence::EncodingMetric {
                backend: BACKEND_SLOT,
                metric: BackendEncodingMetric::Candidates,
                count: stats.candidate_count,
            },
            BackendEvidence::EncodingMetric {
                backend: BACKEND_SLOT,
                metric: BackendEncodingMetric::Conflicts,
                count: stats.conflict_count,
            },
            BackendEvidence::EncodingMetric {
                backend: BACKEND_SLOT,
                metric: BackendEncodingMetric::Costs,
                count: stats.cost_count,
            },
            BackendEvidence::EncodingMetric {
                backend: BACKEND_SLOT,
                metric: BackendEncodingMetric::TupleCosts,
                count: stats.tuple_cost_count,
            },
            BackendEvidence::ObjectivePresence {
                backend: BACKEND_SLOT,
                present: objective.is_some(),
            },
            BackendEvidence::EncodingKind {
                backend: BACKEND_SLOT,
                kind: BackendEncodingKind::DenseOrdinals,
            },
        ];
        // A quantized objective is an approximation the caller must be able to
        // reject on evidence rather than discover as a silent difference in
        // results.
        let mut declared = evidence;
        if let Some(approximate) = fit.filter(|candidate| !candidate.is_exact()) {
            declared.push(BackendEvidence::ObjectiveWeightQuantization {
                backend: BACKEND_SLOT,
                weight_quantum: approximate.quantum(),
                absolute_error_bound: approximate.absolute_error_bound(),
            });
        }
        Ok(Self {
            solver,
            choices,
            objective,
            evidence: declared,
        })
    }

    pub(in crate::candidate_selection) fn into_parts(self) -> PumpkinSelectionModelParts {
        PumpkinSelectionModelParts {
            solver: self.solver,
            choices: self.choices,
            objective: self.objective,
            evidence: self.evidence,
        }
    }
}

#[derive(Clone, Debug)]
pub(in crate::candidate_selection) struct ChoiceVariable {
    pub(in crate::candidate_selection) variable: DomainId,
    pub(in crate::candidate_selection) canonical_rank: DomainId,
}

#[derive(Clone, Debug)]
pub(in crate::candidate_selection) struct DecodedCandidateSelectionSolution {
    pub(in crate::candidate_selection) assignment: CandidateSelectionAssignment,
    pub(in crate::candidate_selection) selected: Vec<CandidateKey>,
}

pub(in crate::candidate_selection) fn terminal_report(
    context: CandidateSolveContext<'_>,
    status: CandidateSelectionStatus,
    evidence: Vec<BackendEvidence>,
) -> CandidateSelectionOutcome {
    let common = common_evidence(context, &status);
    match status {
        CandidateSelectionStatus::Infeasible => CandidateSelectionOutcome::infeasible_from_common()
            .problem(context.index().problem().name.as_str())
            .common(common)
            .residual_evidence(CandidateSelectionResidualEvidence::from_events(evidence))
            .call(),
        CandidateSelectionStatus::Optimal
        | CandidateSelectionStatus::Feasible
        | CandidateSelectionStatus::Unknown => {
            CandidateSelectionOutcome::unknown_without_solution_from_common()
                .problem(context.index().problem().name.as_str())
                .common(common)
                .residual_evidence(CandidateSelectionResidualEvidence::from_events(evidence))
                .call()
        }
        CandidateSelectionStatus::Unsupported { reason: _reason } => {
            CandidateSelectionOutcome::unsupported_from_common()
                .problem(context.index().problem().name.as_str())
                .common(common)
                .additional_evidence(CandidateSelectionResidualEvidence::from_events(evidence))
                .cause(CandidateSelectionTerminalCause::BackendDiagnostic {
                    cause: constraint_solver_core::BackendDiagnosticCause::TranslationUnsupported {
                        phase: constraint_solver_core::BackendDiagnosticPhase::CandidateSelectionTranslation,
                    },
                })
                .call()
        }
    }
}

pub(in crate::candidate_selection) fn solved_report(
    context: CandidateSolveContext<'_>,
    status: CandidateSelectionStatus,
    assignment: CandidateSelectionAssignment,
    selected: &[CandidateKey],
    evidence: Vec<BackendEvidence>,
) -> CandidateSelectionOutcome {
    let index = context.index();
    let problem = index.problem();
    let score = match index.score_candidate_keys(selected) {
        Ok(score) => score,
        Err(_error) => {
            return unsupported_report(
                context,
                CandidateSelectionTerminalCause::ObjectiveEvaluation {
                    term_count: index.costs().len() + index.tuple_costs().len(),
                },
            );
        }
    };
    let solution = constraint_solver_core::CandidateSelectionSolution {
        assignment,
        score,
        rank: 0,
    };
    let common = common_evidence(context, &status);
    match status {
        CandidateSelectionStatus::Optimal => CandidateSelectionOutcome::optimal_from_common()
            .problem(problem.name.as_str())
            .common(common)
            .residual_evidence(CandidateSelectionResidualEvidence::from_events(evidence))
            .observed_solutions(1)
            .solutions(CandidateSelectionNonEmptySolutions::one(solution))
            .call(),
        CandidateSelectionStatus::Feasible => CandidateSelectionOutcome::feasible_from_common()
            .problem(problem.name.as_str())
            .common(common)
            .residual_evidence(CandidateSelectionResidualEvidence::from_events(evidence))
            .observed_solutions(1)
            .solutions(CandidateSelectionNonEmptySolutions::one(solution))
            .call(),
        CandidateSelectionStatus::Infeasible => CandidateSelectionOutcome::infeasible_from_common()
            .problem(problem.name.as_str())
            .common(common)
            .residual_evidence(CandidateSelectionResidualEvidence::from_events(evidence))
            .call(),
        CandidateSelectionStatus::Unknown => {
            CandidateSelectionOutcome::unknown_without_solution_from_common()
                .problem(problem.name.as_str())
                .common(common)
                .residual_evidence(CandidateSelectionResidualEvidence::from_events(evidence))
                .call()
        }
        CandidateSelectionStatus::Unsupported { reason: _reason } => {
            CandidateSelectionOutcome::unsupported_from_common()
                .problem(problem.name.as_str())
                .common(common)
                .additional_evidence(CandidateSelectionResidualEvidence::from_events(evidence))
                .cause(CandidateSelectionTerminalCause::BackendDiagnostic {
                    cause: constraint_solver_core::BackendDiagnosticCause::TranslationUnsupported {
                        phase: constraint_solver_core::BackendDiagnosticPhase::CandidateSelectionTranslation,
                    },
                })
                .call()
        }
    }
}
pub(in crate::candidate_selection) fn common_evidence(
    context: CandidateSolveContext<'_>,
    status: &CandidateSelectionStatus,
) -> CandidateSelectionCommonEvidence {
    let search_termination = match status {
        CandidateSelectionStatus::Optimal | CandidateSelectionStatus::Infeasible => {
            CandidateSelectionSearchTermination::FrontierExhausted
        }
        CandidateSelectionStatus::Feasible | CandidateSelectionStatus::Unknown => {
            match context.budget() {
                CpSolveBudget::AssignmentLimit(limit) => {
                    CandidateSelectionSearchTermination::AssignmentBudgetExhausted { limit }
                }
                CpSolveBudget::SearchCycleLimit(limits) => limits.total().map_or(
                    // A split limit never reaches here: `termination_from_budget`
                    // rejects it as unsupported before the solve starts.
                    CandidateSelectionSearchTermination::FrontierExhausted,
                    |limit| CandidateSelectionSearchTermination::SearchCycleBudgetExhausted {
                        exhausted: ExhaustedSearchCycleLimit::Total(limit),
                    },
                ),
                CpSolveBudget::TimeLimit(limit) => {
                    CandidateSelectionSearchTermination::TimeBudgetExhausted { limit }
                }
                // An unbounded solve that returns `Feasible` or `Unknown` was
                // stopped by nothing this vocabulary can name, which is a
                // different defect and not one this arm can repair.
                CpSolveBudget::Unbounded => CandidateSelectionSearchTermination::FrontierExhausted,
            }
        }
        CandidateSelectionStatus::Unsupported { .. } => {
            return not_started_common_evidence(context);
        }
    };
    common_evidence_for_stop(
        context,
        CandidateSelectionTerminationDisposition::Terminated(search_termination),
    )
}

pub(in crate::candidate_selection) fn common_evidence_for_stop(
    context: CandidateSolveContext<'_>,
    stop: CandidateSelectionTerminationDisposition,
) -> CandidateSelectionCommonEvidence {
    let termination = match stop {
        CandidateSelectionTerminationDisposition::NotStarted => {
            return not_started_common_evidence(context);
        }
        CandidateSelectionTerminationDisposition::BackendFailed => {
            return CandidateSelectionCommonEvidence::backend_failed_without_work()
                .backend(BACKEND_SLOT)
                .problem_shape(context.index().problem_shape())
                .pool_request(context.pool())
                .budget(context.budget())
                .call();
        }
        CandidateSelectionTerminationDisposition::Terminated(termination) => termination,
    };
    CandidateSelectionCommonEvidence::terminated_without_work()
        .backend(BACKEND_SLOT)
        .problem_shape(context.index().problem_shape())
        .pool_request(context.pool())
        .budget(context.budget())
        .termination(termination)
        .assignments(CandidateSelectionAssignmentsDisposition::Unavailable)
        .call()
}

fn not_started_common_evidence(
    context: CandidateSolveContext<'_>,
) -> CandidateSelectionCommonEvidence {
    CandidateSelectionCommonEvidence::not_started()
        .backend(BACKEND_SLOT)
        .problem_shape(context.index().problem_shape())
        .pool_request(context.pool())
        .budget(context.budget())
        .call()
}

pub(in crate::candidate_selection) fn unsupported_report(
    context: CandidateSolveContext<'_>,
    cause: CandidateSelectionTerminalCause,
) -> CandidateSelectionOutcome {
    CandidateSelectionOutcome::unsupported_from_common()
        .problem(context.index().problem().name.as_str())
        .common(not_started_common_evidence(context))
        .cause(cause)
        .call()
}

pub(in crate::candidate_selection) fn assignment_from_solution(
    solution: impl ProblemSolution,
    choices: &ChoiceVariables,
    index: &CandidateSelectionIndex,
) -> Result<DecodedCandidateSelectionSolution, TranslationFailure> {
    let mut selected = Vec::with_capacity(choices.len());
    for (item, choice) in index.item_keys().zip(choices) {
        let ordinal = solution.get_integer_value(choice.variable);
        let ordinal_index = usize::try_from(ordinal).map_err(|_error| {
            TranslationFailure::unsupported(format!(
                "Pumpkin returned negative candidate ordinal {ordinal} for {}",
                index.item_id(item)
            ))
        })?;
        let candidate = index.candidate_key_at(item, ordinal_index).ok_or_else(|| {
            TranslationFailure::unsupported(format!(
                "Pumpkin returned candidate ordinal {ordinal} outside domain for {}",
                index.item_id(item)
            ))
        })?;
        selected.push(candidate);
    }
    Ok(DecodedCandidateSelectionSolution {
        assignment: index.assignment_from_candidate_keys(&selected),
        selected,
    })
}

fn add_choice_variables(
    solver: &mut Solver,
    index: &CandidateSelectionIndex,
) -> Result<ChoiceVariables, TranslationFailure> {
    let mut choices = Vec::with_capacity(index.item_count());
    for item in index.item_keys() {
        debug_assert_eq!(
            choices.len(),
            item.index(),
            "items must arrive in ordinal order"
        );
        let upper = i32_index(
            index
                .candidate_count_for_item(item)
                .checked_sub(1)
                .ok_or_else(|| {
                    TranslationFailure::unsupported(format!(
                        "item {} has no candidates",
                        index.item_id(item)
                    ))
                })?,
            format!("candidate upper ordinal for {}", index.item_id(item)),
        )?;
        let variable =
            solver.new_named_bounded_integer(0, upper, format!("choice:{}", index.item_id(item)));
        let canonical_rank = add_canonical_rank_variable(solver, index, item, variable, upper)?;
        choices.push(ChoiceVariable {
            variable,
            canonical_rank,
        });
    }
    Ok(choices)
}

fn add_conflicts(
    solver: &mut Solver,
    index: &CandidateSelectionIndex,
    choices: &ChoiceVariables,
) -> Result<(), TranslationFailure> {
    for conflict in index.conflicts() {
        let left = conflict.left();
        let right = conflict.right();
        let left_ordinal = i32_ordinal(left, index)?;
        let right_ordinal = i32_ordinal(right, index)?;
        if left.item() == right.item() && left_ordinal != right_ordinal {
            continue;
        }
        let left_variable = choice_variable(choices, left.item(), index)?;
        let tag = solver.new_constraint_tag();
        if left.item() == right.item() {
            post(
                solver,
                negative_table([left_variable.variable], vec![vec![left_ordinal]], tag),
                "candidate-conflict",
            )?;
            continue;
        }
        let right_variable = choice_variable(choices, right.item(), index)?;
        post(
            solver,
            negative_table(
                [left_variable.variable, right_variable.variable],
                vec![vec![left_ordinal, right_ordinal]],
                tag,
            ),
            "candidate-conflict",
        )?;
    }
    Ok(())
}

pub(in crate::candidate_selection) fn choice_domain_variable(
    choices: &ChoiceVariables,
    item: ItemKey,
    index: &CandidateSelectionIndex,
) -> Result<DomainId, TranslationFailure> {
    choice_variable(choices, item, index).map(|choice| choice.variable)
}

pub(super) fn choice_variable<'choices>(
    choices: &'choices ChoiceVariables,
    item: ItemKey,
    index: &CandidateSelectionIndex,
) -> Result<&'choices ChoiceVariable, TranslationFailure> {
    choices.get(item.index()).ok_or_else(|| {
        TranslationFailure::unsupported(format!("missing item variable {}", index.item_id(item)))
    })
}

pub(in crate::candidate_selection) fn i32_ordinal(
    candidate: CandidateKey,
    index: &CandidateSelectionIndex,
) -> Result<i32, TranslationFailure> {
    i32::try_from(candidate.ordinal()).map_err(|_error| {
        TranslationFailure::unsupported(format!(
            "candidate ordinal for {}:{} is outside i32 range",
            index.item_id(candidate.item()),
            index.candidate_id(candidate)
        ))
    })
}

fn i32_index(value: usize, context: impl AsRef<str>) -> Result<i32, TranslationFailure> {
    i32::try_from(value).map_err(|_error| {
        TranslationFailure::unsupported(format!("{} is outside i32 range", context.as_ref()))
    })
}
