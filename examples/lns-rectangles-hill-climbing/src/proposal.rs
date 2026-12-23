// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Consuming v2 proposal producer for one-rectangle hill climbing.

use constraint_solver_lns::{
    CandidateAttempt, ChangedValue, CountedWork, OrderedValues, ProposalContext, ProposalData,
    ProposalMenu, Propose, RelationEdge, RelationEdges, ReproducibleRng as _, advance_or_finish,
};

use crate::{Position, RectangleArrangement, RectangleMoveCandidate};

/// Generates a single legal move and advances through all seven producer stages.
#[derive(Clone, Copy, Debug, Default)]
pub struct MoveOneRectangle;

impl MoveOneRectangle {
    /// Generates a move for the selected rectangle without lifecycle bookkeeping.
    #[must_use]
    #[expect(
        clippy::integer_division,
        clippy::integer_division_remainder_used,
        reason = "decoding a drawn index into (x, y) grid coordinates is exact"
    )]
    pub fn generate(
        problem: &RectangleArrangement,
        current: &constraint_solver_lns::EvaluatedState<RectangleArrangement>,
        rng: &mut constraint_solver_lns::DeterministicRng,
        slot: usize,
    ) -> Option<(Vec<Position>, RectangleMoveCandidate)> {
        let size = *problem.sizes().get(slot)?;
        let columns = u64::from(problem.grid().width.saturating_sub(size.width)) + 1;
        let rows = u64::from(problem.grid().height.saturating_sub(size.height)) + 1;
        let alternatives = columns.checked_mul(rows)?.checked_sub(1)?;
        let drawn = rng.choose_u64_below(alternatives)?;
        let current_pos = *current.state().get(slot)?;
        let current_index = u64::from(current_pos.y) * columns + u64::from(current_pos.x);
        let position_index = if drawn >= current_index {
            drawn + 1
        } else {
            drawn
        };
        let x = u32::try_from(position_index % columns).ok()?;
        let y = u32::try_from(position_index / columns).ok()?;
        let to = Position { x, y };
        let mut next = current.state().clone();
        next[slot] = to;
        Some((
            next,
            RectangleMoveCandidate {
                assignments: vec![(slot, to)],
            },
        ))
    }
}

impl Propose<RectangleArrangement> for MoveOneRectangle {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, RectangleArrangement, Self::PolicyView>,
        menu: ProposalMenu<'menu, RectangleArrangement>,
    ) -> ProposalData<'menu, RectangleArrangement> {
        let action_count = menu.actions().len();
        if action_count == 0 {
            return menu
                .failed(
                    CountedWork(0),
                    constraint_solver_lns::PhaseFailure::new(
                        constraint_solver_lns::PhaseFailureCode::ProducerRejected,
                        0,
                    ),
                )
                .finish_empty();
        }
        let (problem, current, (), rng, _) = context.into_parts();
        let singleton_count = menu
            .actions()
            .filter(|action| action.evidence().slots().len() == 1)
            .count();
        let Some(index) = rng.choose_index(singleton_count) else {
            return menu
                .failed(
                    CountedWork(0),
                    constraint_solver_lns::PhaseFailure::new(
                        constraint_solver_lns::PhaseFailureCode::ProducerRejected,
                        u64::try_from(singleton_count).unwrap_or(u64::MAX),
                    ),
                )
                .finish_empty();
        };
        let Some(action) = menu
            .actions()
            .filter(|action| action.evidence().slots().len() == 1)
            .nth(index)
        else {
            return menu
                .failed(
                    CountedWork(u64::try_from(index).unwrap_or(u64::MAX)),
                    constraint_solver_lns::PhaseFailure::new(
                        constraint_solver_lns::PhaseFailureCode::ProducerRejected,
                        u64::try_from(index).unwrap_or(u64::MAX),
                    ),
                )
                .finish_empty();
        };
        let selection_used = CountedWork(action.ordinal().get().saturating_add(1));
        let selected = advance_or_finish!(menu.select(action, selection_used));
        let requested = selected.requested();
        let Some(slot) = requested.get(0).copied() else {
            return selected
                .failed(
                    CountedWork(1),
                    constraint_solver_lns::PhaseFailure::new(
                        constraint_solver_lns::PhaseFailureCode::ProducerRejected,
                        0,
                    ),
                )
                .finish_empty();
        };
        let realized = OrderedValues::singleton(slot);
        let Ok(requested_to_realized) =
            RelationEdges::try_new(vec![RelationEdge::new(slot, slot)], requested, &realized)
        else {
            return selected
                .failed(
                    CountedWork(1),
                    constraint_solver_lns::PhaseFailure::new(
                        constraint_solver_lns::PhaseFailureCode::ProducerRejected,
                        u64::try_from(slot).unwrap_or(u64::MAX),
                    ),
                )
                .finish_empty();
        };
        let realized_stage = advance_or_finish!(selected.realize(
            realized.clone(),
            requested_to_realized,
            CountedWork(1)
        ));
        let repair = advance_or_finish!(realized_stage.repair_constructed(CountedWork(1)));
        let Some((state, evidence)) = Self::generate(problem, current, rng, slot) else {
            return repair
                .failed(
                    CountedWork(0),
                    constraint_solver_lns::PhaseFailure::new(
                        constraint_solver_lns::PhaseFailureCode::ProducerRejected,
                        u64::try_from(slot).unwrap_or(u64::MAX),
                    ),
                )
                .finish_empty();
        };
        let attempted = advance_or_finish!(repair.attempt(evidence, CountedWork(1)));
        let (before, after) = (current.state()[slot], state[slot]);
        finish_materialization(attempted, state, slot, before, after, &realized)
    }
}

fn finish_materialization<'menu>(
    attempted: CandidateAttempt<'menu, RectangleArrangement>,
    state: Vec<Position>,
    slot: usize,
    before: Position,
    after: Position,
    realized: &OrderedValues<usize>,
) -> ProposalData<'menu, RectangleArrangement> {
    let Ok(change) = ChangedValue::try_new(slot, before, after) else {
        return attempted
            .failed(
                CountedWork(1),
                constraint_solver_lns::PhaseFailure::new(
                    constraint_solver_lns::PhaseFailureCode::OutputRejected,
                    u64::try_from(slot).unwrap_or(u64::MAX),
                ),
            )
            .finish_empty();
    };
    let changed = OrderedValues::singleton(change.clone());
    let Ok(changed_to_realized) =
        RelationEdges::try_new(vec![RelationEdge::new(change, slot)], &changed, realized)
    else {
        return attempted
            .failed(
                CountedWork(1),
                constraint_solver_lns::PhaseFailure::new(
                    constraint_solver_lns::PhaseFailureCode::OutputRejected,
                    u64::try_from(slot).unwrap_or(u64::MAX),
                ),
            )
            .finish_empty();
    };
    advance_or_finish!(attempted.materialize(state, changed, changed_to_realized, CountedWork(1)))
        .propose_empty()
}
