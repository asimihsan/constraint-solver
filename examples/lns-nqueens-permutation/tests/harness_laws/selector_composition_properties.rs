// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://www.mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated integration laws for selector-owned permutation repair.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding normalizes generated nonzero sizes"
)]

use std::num::NonZeroUsize;

use constraint_solver_example_lns_nqueens_permutation::{
    PermutationNQueens, RepermuteColumns, RepermuteWorkspace, random_permutation,
};
use constraint_solver_lns::{
    DeclaredAction, DestroySize, DeterministicRng, EvaluatedState, LegalVariables, Problem as _,
    Repair as _, RepairResult, ReproducibleRng as _, RunSetupEvaluation, ScoreFreed,
    ScoredSelectionOutcome, ScoredSelectionWorkspace, ScorerInvocation, ScorerPreflight,
    ScoringContext, SelectFreed, ShuffleRngExt as _, VariableId, VariableScoreRow,
    with_scored_variables,
};
use proptest::prelude::{ProptestConfig, any, proptest};

#[derive(Clone)]
struct OrderedSelector {
    order: Vec<VariableId>,
}

struct MembershipScorer {
    members: Vec<VariableId>,
    reverse_rows: bool,
}

impl ScoreFreed<PermutationNQueens> for MembershipScorer {
    type Workspace = ();
    type ProjectionWork = usize;
    type ScorerWork = usize;
    type AbstentionCause = ();
    type Failure = ();

    fn score(
        &self,
        context: ScoringContext<'_, '_, PermutationNQueens>,
        _workspace: &mut Self::Workspace,
        rows: &mut Vec<VariableScoreRow>,
    ) -> ScorerInvocation<usize, usize, (), ()> {
        let legal = context.legal();
        let variables: Vec<_> = if self.reverse_rows {
            legal.iter().rev().collect()
        } else {
            legal.iter().collect()
        };
        rows.extend(variables.into_iter().map(|variable| {
            let score = if self.members.contains(&variable) {
                1.0_f64
            } else {
                0.0_f64
            };
            VariableScoreRow::new(variable, score)
        }));
        ScorerInvocation::Scores {
            projection: legal.len(),
            scorer: legal.len(),
        }
    }
}

impl SelectFreed<PermutationNQueens> for OrderedSelector {
    type Workspace = ();

    fn select(
        &self,
        _problem: &PermutationNQueens,
        _current: &EvaluatedState<PermutationNQueens>,
        _legal: LegalVariables<'_>,
        destroy: DestroySize,
        _rng: &mut DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        selected.extend(self.order.iter().copied().take(destroy.get()));
    }
}

use super::is_permutation;

fn law_ordered_selector_preserves_permutation(
    side_tag: u8,
    order_tags: Vec<u8>,
    destroy_tag: u8,
    seed: u64,
) {
    let side = side_tag.rem_euclid(13).saturating_add(4);
    let mut order = Vec::new();
    for tag in order_tags.into_iter().take(24) {
        let variable = VariableId(u32::from(tag.rem_euclid(side)));
        if !order.contains(&variable) {
            order.push(variable);
        }
    }
    if order.is_empty() {
        order.push(VariableId(0));
    }
    let destroy_value = usize::from(destroy_tag)
        .rem_euclid(order.len())
        .saturating_add(1);
    let destroy =
        DestroySize::new(NonZeroUsize::new(destroy_value).expect("normalized destroy is nonzero"));
    let problem = PermutationNQueens::new(side);
    let mut initial_rng = DeterministicRng::new(seed).fork("ordered-selector-start");
    let initial = random_permutation(side, &mut initial_rng);
    let current = RunSetupEvaluation::evaluate(&problem, initial)
        .into_parts()
        .0;
    let selected_columns: Vec<usize> = order
        .iter()
        .take(destroy.get())
        .map(|variable| variable.slot_within(usize::from(side)))
        .collect::<Option<Vec<_>>>()
        .expect("generated selector order is inside the board");

    // Independent repair oracle: copy exactly the rows named by the selector
    // in its ordered output sequence, consume an independently forked stream
    // with the same shuffle, and put those rows back into those same slots.
    // This checks selected identity/order and the repair RNG cursor rather
    // than merely checking that the result remains some permutation.
    let mut expected = current.state().clone();
    let mut freed_rows: Vec<u8> = selected_columns
        .iter()
        .map(|&column| expected[column])
        .collect();
    let mut expected_rng = DeterministicRng::new(seed).fork("ordered-selector-repair");
    freed_rows.shuffle_with_rng(&mut expected_rng);
    for (&column, &row) in selected_columns.iter().zip(&freed_rows) {
        expected[column] = row;
    }

    let repair = RepermuteColumns::new(OrderedSelector {
        order: order.clone(),
    });
    let mut repair_rng = DeterministicRng::new(seed).fork("ordered-selector-repair");
    let mut workspace = RepermuteWorkspace::<()>::default();
    let requested = problem.requested_scope(&DeclaredAction { destroy });
    let next = match repair.repair(
        constraint_solver_lns::RepairContext {
            problem: &problem,
            current: &current,
            destroy,
            requested: &requested,
            rng: &mut repair_rng,
        },
        &mut workspace,
    ) {
        RepairResult::Candidate { materialized, .. } => Some(materialized.state),
        RepairResult::RealizationPassed { .. }
        | RepairResult::RealizationFailed { .. }
        | RepairResult::RealizationUnavailable { .. }
        | RepairResult::RepairConstructionFailed { .. }
        | RepairResult::RepairConstructionUnavailable { .. }
        | RepairResult::BackendFailed { .. }
        | RepairResult::BackendUnavailable { .. }
        | RepairResult::MaterializationFailed { .. }
        | RepairResult::MaterializationUnavailable { .. } => None,
    }
    .expect("permutation repair always produces a candidate");
    assert!(
        is_permutation(&next, side),
        "any validated selector order must preserve the permutation"
    );
    assert_eq!(
        next, expected,
        "selected identities and order must drive repair"
    );
    assert_eq!(
        repair_rng.evidence(),
        expected_rng.evidence(),
        "repair must consume exactly the selector's independent shuffle stream"
    );
    for (column, &value) in next.iter().enumerate() {
        if !selected_columns.contains(&column) {
            assert_eq!(
                value,
                current.state()[column],
                "unselected column {column} must remain unchanged"
            );
        }
    }
}

#[test]
fn scored_membership_permutations_drive_one_canonical_teacher_result() {
    let side = 8_u8;
    let problem = PermutationNQueens::new(side);
    let mut initial_rng = DeterministicRng::new(41).fork("scored-membership-start");
    let current =
        RunSetupEvaluation::evaluate(&problem, random_permutation(side, &mut initial_rng))
            .into_parts()
            .0;
    let destroy = DestroySize::new(NonZeroUsize::new(3).expect("three is nonzero"));

    let select = |reverse_rows: bool| {
        let scorer = ScorerPreflight::<_, ()>::ready(MembershipScorer {
            members: vec![VariableId(6), VariableId(1), VariableId(4)],
            reverse_rows,
        })
        .into_ready()
        .expect("fixture scorer is admitted");
        let mut workspace = ScoredSelectionWorkspace::new(());
        with_scored_variables(
            &problem,
            &current,
            &scorer,
            destroy,
            &mut workspace,
            |outcome| match outcome {
                ScoredSelectionOutcome::Selected { selection, .. } => {
                    Some(selection.ids().collect::<Vec<_>>())
                }
                ScoredSelectionOutcome::Abstained { .. }
                | ScoredSelectionOutcome::Failed { .. }
                | ScoredSelectionOutcome::DomainTooSmall { .. } => None,
            },
        )
        .expect("complete finite membership scores select")
    };
    let forward = select(false);
    let reverse = select(true);
    assert_eq!(forward, [VariableId(1), VariableId(4), VariableId(6)]);
    assert_eq!(reverse, forward);

    let repair_state = |order: Vec<VariableId>| {
        let repair = RepermuteColumns::new(OrderedSelector { order });
        let mut workspace = RepermuteWorkspace::<()>::default();
        let mut repair_rng = DeterministicRng::new(43).fork("scored-membership-repair");
        let requested = problem.requested_scope(&DeclaredAction { destroy });
        let result = repair.repair(
            constraint_solver_lns::RepairContext {
                problem: &problem,
                current: &current,
                destroy,
                requested: &requested,
                rng: &mut repair_rng,
            },
            &mut workspace,
        );
        let RepairResult::Candidate { materialized, .. } = result else {
            panic!("canonical scored selection produces a teacher candidate")
        };
        (materialized.state, repair_rng.evidence())
    };
    assert_eq!(repair_state(forward), repair_state(reverse));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn ordered_selector_preserves_permutation(
        side in any::<u8>(), order in proptest::collection::vec(any::<u8>(), 0..=24),
        destroy in any::<u8>(), seed in any::<u64>()
    ) {
        law_ordered_selector_preserves_permutation(side, order, destroy, seed);
    }
}
