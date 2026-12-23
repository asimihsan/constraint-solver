// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://www.mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated integration laws for selector-owned rectangle repairs.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding normalizes generated nonzero budgets"
)]

use std::cell::Cell;
use std::num::{NonZeroU64, NonZeroUsize};
use std::rc::Rc;

use constraint_solver_example_lns_rectangles_destroy_repair::{
    RelocateTowardPartners, RelocateWithFallback, solve_with, tight_instance,
};
use constraint_solver_example_lns_rectangles_hill_climbing::{
    Position, RectangleArrangement, RectangleMoveAction, Size,
};
use constraint_solver_lns::{
    DestroySize, DeterministicRng, EvaluatedState, LegalVariables, NoopRecorder, Problem as _,
    Repair, RepairResult, ReproducibleRng as _, RunSetupEvaluation, ScoreFreed,
    ScoredSelectionOutcome, ScoredSelectionWorkspace, ScorerInvocation, ScorerPreflight,
    ScoringContext, SelectFreed, VariableId, VariableScoreRow, with_scored_variables,
};
use proptest::prelude::{ProptestConfig, any, proptest};

#[derive(Clone)]
struct TrackingSelector {
    selected: Rc<Cell<u64>>,
}

impl SelectFreed<RectangleArrangement> for TrackingSelector {
    type Workspace = ();

    fn select(
        &self,
        _problem: &RectangleArrangement,
        current: &EvaluatedState<RectangleArrangement>,
        _legal: LegalVariables<'_>,
        _destroy: DestroySize,
        _rng: &mut DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        self.selected.set(self.selected.get().saturating_add(1));
        if !current.state().is_empty() {
            selected.push(VariableId(0));
        }
    }
}

#[derive(Clone, Copy)]
struct OneRectangleSelector(usize);

struct IdentityScorer(VariableId);

impl ScoreFreed<RectangleArrangement> for IdentityScorer {
    type Workspace = ();
    type ProjectionWork = usize;
    type ScorerWork = usize;
    type AbstentionCause = ();
    type Failure = ();

    fn score(
        &self,
        context: ScoringContext<'_, '_, RectangleArrangement>,
        _workspace: &mut Self::Workspace,
        rows: &mut Vec<VariableScoreRow>,
    ) -> ScorerInvocation<usize, usize, (), ()> {
        let legal = context.legal();
        rows.extend(legal.iter().rev().map(|variable| {
            VariableScoreRow::new(variable, if variable == self.0 { 1.0_f64 } else { 0.0_f64 })
        }));
        ScorerInvocation::Scores {
            projection: legal.len(),
            scorer: legal.len(),
        }
    }
}

impl SelectFreed<RectangleArrangement> for OneRectangleSelector {
    type Workspace = ();

    fn select(
        &self,
        _problem: &RectangleArrangement,
        _current: &EvaluatedState<RectangleArrangement>,
        _legal: LegalVariables<'_>,
        _destroy: DestroySize,
        _rng: &mut DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        selected.push(VariableId(
            u32::try_from(self.0).expect("law rectangle indexes fit VariableId"),
        ));
    }
}

fn identity_fixture() -> (RectangleArrangement, Vec<Position>) {
    let problem = RectangleArrangement::new(
        vec![
            Size {
                width: 2,
                height: 2
            };
            3
        ],
        vec![],
        Size {
            width: 30,
            height: 30,
        },
        0,
        (1, 1),
    );
    let initial = vec![
        Position { x: 0, y: 0 },
        Position { x: 28, y: 0 },
        Position { x: 0, y: 28 },
    ];
    (problem, initial)
}

/// Independent oracle for the identity fixture: with no connections, one
/// freed 2x2 rectangle is pulled to the unique grid-center position, while
/// every non-selected slot remains byte-for-byte unchanged.
fn identity_oracle(initial: &[Position], selected: usize) -> Vec<Position> {
    let mut expected = initial.to_vec();
    expected[selected] = Position { x: 14, y: 14 };
    expected
}

/// The selector's chosen rectangle identity controls the exact candidate
/// mutation. This catches a repair that merely counts selected variables or
/// replaces a fixed slot while still preserving a permutation/count law.
fn law_requested_identity_drives_exact_candidate(identity_tag: u8, seed: u64) {
    let proposed = usize::from(identity_tag).rem_euclid(3);
    let (problem, initial) = identity_fixture();
    let current = RunSetupEvaluation::evaluate(&problem, initial.clone())
        .into_parts()
        .0;
    let destroy = DestroySize::new(std::num::NonZeroUsize::MIN);
    let scorer = ScorerPreflight::<_, ()>::ready(IdentityScorer(VariableId(
        u32::try_from(proposed).expect("fixture identity fits VariableId"),
    )))
    .into_ready()
    .expect("fixture scorer is admitted");
    let mut scoring_workspace = ScoredSelectionWorkspace::new(());
    let selected = with_scored_variables(
        &problem,
        &current,
        &scorer,
        destroy,
        &mut scoring_workspace,
        |outcome| match outcome {
            ScoredSelectionOutcome::Selected { selection, .. } => selection.slots().next(),
            ScoredSelectionOutcome::Abstained { .. }
            | ScoredSelectionOutcome::Failed { .. }
            | ScoredSelectionOutcome::DomainTooSmall { .. } => None,
        },
    )
    .expect("complete identity scores select one slot");
    assert_eq!(
        selected, proposed,
        "scored identity must select proposed slot"
    );
    let mut repair_rng = DeterministicRng::new(seed).fork("identity-law");
    let repair = RelocateTowardPartners::new(OneRectangleSelector(selected));
    let mut workspace = repair.new_workspace();
    let action = RectangleMoveAction::try_new(destroy, vec![selected])
        .expect("a singleton request is unique");
    let requested = problem.requested_scope(&action);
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
    assert!(
        matches!(result, RepairResult::Candidate { .. }),
        "the roomy identity fixture always has a legal center move",
    );
    let RepairResult::Candidate { materialized, .. } = result else {
        return;
    };
    let actual = materialized.state;
    let expected = identity_oracle(&initial, selected);
    assert_eq!(
        actual, expected,
        "selected identity must drive the mutation"
    );

    for other in 0..3 {
        if other != selected {
            assert_ne!(
                expected,
                identity_oracle(&initial, other),
                "distinct selected identities must produce distinct candidates",
            );
        }
    }
}

fn law_selector_is_owned_and_selects_once_per_iteration<R>(
    repair: R,
    selected: &Cell<u64>,
    budget: NonZeroU64,
    seed: u64,
) where
    R: Repair<RectangleArrangement>,
{
    let report = solve_with(
        repair,
        tight_instance(),
        DestroySize::new(NonZeroUsize::MIN),
        &DeterministicRng::new(seed),
        budget,
        NoopRecorder,
    );
    assert_eq!(
        selected.get(),
        report.iterations,
        "the owned selector must drive every repair attempt"
    );
}

fn law_both_repairs_compose_with_stateful_selection(budget_tag: u8, seed: u64) {
    let budget = NonZeroU64::new(u64::from(budget_tag.rem_euclid(12)).saturating_add(1))
        .expect("normalized budgets are nonzero");

    let naive_selected = Rc::new(Cell::new(0));
    law_selector_is_owned_and_selects_once_per_iteration(
        RelocateTowardPartners::new(TrackingSelector {
            selected: Rc::clone(&naive_selected),
        }),
        &naive_selected,
        budget,
        seed,
    );

    let fallback_selected = Rc::new(Cell::new(0));
    law_selector_is_owned_and_selects_once_per_iteration(
        RelocateWithFallback::new(TrackingSelector {
            selected: Rc::clone(&fallback_selected),
        }),
        &fallback_selected,
        budget,
        seed,
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn both_repairs_compose_with_stateful_selection(
        budget in any::<u8>(), seed in any::<u64>()
    ) {
        law_both_repairs_compose_with_stateful_selection(budget, seed);
    }

    #[test]
    fn requested_identity_drives_exact_candidate(identity in any::<u8>(), seed in any::<u64>()) {
        law_requested_identity_drives_exact_candidate(identity, seed);
    }
}
