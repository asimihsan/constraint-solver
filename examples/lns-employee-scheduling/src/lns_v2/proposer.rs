// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_lns::{
    CandidateAttempt, ChangedValue, DeterministicRng, EvaluatedState, OrderedValues, Problem as _,
    ProposalContext, ProposalData, ProposalMenu, Propose, RealizedAction, RelationEdge,
    RelationEdges, RepairConstructed, ReproducibleRng as _, SelectedAction, advance_or_finish,
};

use super::problem::{ScheduleCandidate, ScheduleProblem};
use super::work::{SchedulePhaseFailure, ScheduleUsed};
use crate::Shift;

/// A deterministic single-change repair producer for the walkthrough.
#[derive(Default)]
pub struct ScheduleProposer;

impl Propose<ScheduleProblem> for ScheduleProposer {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, ScheduleProblem, Self::PolicyView>,
        menu: ProposalMenu<'menu, ScheduleProblem>,
    ) -> ProposalData<'menu, ScheduleProblem> {
        let action_count = menu.actions().len();
        if action_count == 0 {
            return menu
                .failed(
                    ScheduleUsed {
                        starts: 1,
                        units: 0,
                    },
                    SchedulePhaseFailure::EmptyMenu,
                )
                .finish_empty();
        }
        let (problem, current, (), rng, _) = context.into_parts();
        let Some(index) = rng.choose_index(action_count) else {
            return menu
                .failed(
                    ScheduleUsed {
                        starts: 1,
                        units: 0,
                    },
                    SchedulePhaseFailure::SelectionChoiceUnavailable {
                        actions: action_count,
                    },
                )
                .finish_empty();
        };
        let Some(action) = menu.actions().nth(index) else {
            return menu
                .failed(
                    ScheduleUsed {
                        starts: 1,
                        units: u64::try_from(index + 1).unwrap_or(u64::MAX),
                    },
                    SchedulePhaseFailure::SelectedActionMissing {
                        index,
                        actions: action_count,
                    },
                )
                .finish_empty();
        };
        let request = *action.evidence();
        let selected = advance_or_finish!(menu.select(
            action,
            ScheduleUsed {
                starts: 1,
                units: u64::try_from(index + 1).unwrap_or(u64::MAX)
            }
        ));

        realize_selected(problem, current, rng, selected, request)
    }
}

fn realize_selected<'menu>(
    problem: &ScheduleProblem,
    current: &EvaluatedState<ScheduleProblem>,
    rng: &mut DeterministicRng,
    selected: SelectedAction<'menu, ScheduleProblem>,
    request: super::ScheduleRequest,
) -> ProposalData<'menu, ScheduleProblem> {
    let realized_values = problem.dependency_scope(request);
    let requested = selected.requested();
    let realization_used = ScheduleUsed {
        starts: 1,
        units: u64::try_from(realized_values.len()).unwrap_or(u64::MAX),
    };
    let realized = match OrderedValues::try_new(realized_values.clone()) {
        Ok(realized) => realized,
        Err(cause) => {
            return selected
                .failed(
                    realization_used,
                    SchedulePhaseFailure::DependencyScopeInvalid { request, cause },
                )
                .finish_empty();
        }
    };
    let request_edges = realized_values
        .iter()
        .copied()
        .map(|cell| RelationEdge::new(request, cell))
        .collect();
    let requested_to_realized = match RelationEdges::try_new(request_edges, requested, &realized) {
        Ok(relation) => relation,
        Err(cause) => {
            return selected
                .failed(
                    realization_used,
                    SchedulePhaseFailure::RequestedRelationInvalid { request, cause },
                )
                .finish_empty();
        }
    };
    let realized_stage =
        advance_or_finish!(selected.realize(realized, requested_to_realized, realization_used));

    construct_repair(
        problem,
        current,
        rng,
        realized_stage,
        request,
        realized_values,
    )
}

fn construct_repair<'menu>(
    problem: &ScheduleProblem,
    current: &EvaluatedState<ScheduleProblem>,
    rng: &mut DeterministicRng,
    realized_stage: RealizedAction<'menu, ScheduleProblem>,
    request: super::ScheduleRequest,
    realized_values: Vec<super::ScheduleCell>,
) -> ProposalData<'menu, ScheduleProblem> {
    let alternatives: Vec<_> = realized_values
        .iter()
        .flat_map(|cell| {
            problem
                .alternatives(*cell)
                .iter()
                .copied()
                .filter_map(move |shift| {
                    let slot = problem.inventory().instance.slot(cell.employee, cell.day);
                    (current.state()[slot] != shift).then_some((*cell, shift))
                })
        })
        .collect();
    let construction_used = ScheduleUsed {
        starts: 1,
        units: u64::try_from(alternatives.len()).unwrap_or(u64::MAX),
    };
    if alternatives.is_empty() {
        return realized_stage
            .failed(
                construction_used,
                SchedulePhaseFailure::NoAlternative {
                    employee: request.employee,
                    day: request.day,
                },
            )
            .finish_empty();
    }
    let repair = advance_or_finish!(realized_stage.repair_constructed(construction_used));

    attempt_repair(problem, current, rng, repair, alternatives, realized_values)
}

fn attempt_repair<'menu>(
    problem: &ScheduleProblem,
    current: &EvaluatedState<ScheduleProblem>,
    rng: &mut DeterministicRng,
    repair: RepairConstructed<'menu, ScheduleProblem>,
    alternatives: Vec<(super::ScheduleCell, Shift)>,
    realized_values: Vec<super::ScheduleCell>,
) -> ProposalData<'menu, ScheduleProblem> {
    // The backend chooses one constructed alternative. It deliberately
    // does not evaluate candidates: the engine owns the sole authoritative
    // transaction evaluation after materialization.
    let Some(alternative_index) = rng.choose_index(alternatives.len()) else {
        return repair
            .failed(
                ScheduleUsed {
                    starts: 1,
                    units: 0,
                },
                SchedulePhaseFailure::BackendChoiceUnavailable {
                    alternatives: alternatives.len(),
                },
            )
            .finish_empty();
    };
    let (cell, after) = alternatives[alternative_index];
    let mut state = current.state().clone();
    state[problem.inventory().instance.slot(cell.employee, cell.day)] = after;
    let before = current.state()[problem.inventory().instance.slot(cell.employee, cell.day)];
    let backend_used = ScheduleUsed {
        starts: 1,
        units: 1,
    };
    let attempted = advance_or_finish!(repair.attempt(
        ScheduleCandidate {
            cell,
            before,
            after,
            alternatives_considered: u64::try_from(alternatives.len()).unwrap_or(u64::MAX)
        },
        backend_used
    ));

    materialize_candidate(attempted, state, cell, before, after, realized_values)
}

fn materialize_candidate(
    attempted: CandidateAttempt<'_, ScheduleProblem>,
    state: Vec<Shift>,
    cell: super::ScheduleCell,
    before: Shift,
    after: Shift,
    realized_values: Vec<super::ScheduleCell>,
) -> ProposalData<'_, ScheduleProblem> {
    let materialization_used = ScheduleUsed {
        starts: 1,
        units: 1,
    };
    let change = match ChangedValue::try_new(cell, before, after) {
        Ok(change) => change,
        Err(cause) => {
            return attempted
                .failed(
                    materialization_used,
                    SchedulePhaseFailure::ChangedValueInvalid { cell, cause },
                )
                .finish_empty();
        }
    };
    let changed = OrderedValues::singleton(change.clone());
    let realized_domain = match OrderedValues::try_new(realized_values) {
        Ok(realized_domain) => realized_domain,
        Err(cause) => {
            return attempted
                .failed(
                    materialization_used,
                    SchedulePhaseFailure::MaterializationScopeInvalid { cause },
                )
                .finish_empty();
        }
    };
    let changed_to_realized = match RelationEdges::try_new(
        vec![RelationEdge::new(change, cell)],
        &changed,
        &realized_domain,
    ) {
        Ok(relation) => relation,
        Err(cause) => {
            return attempted
                .failed(
                    materialization_used,
                    SchedulePhaseFailure::ChangedRelationInvalid { cause },
                )
                .finish_empty();
        }
    };
    advance_or_finish!(attempted.materialize(
        state,
        changed,
        changed_to_realized,
        materialization_used
    ))
    .propose_empty()
}
