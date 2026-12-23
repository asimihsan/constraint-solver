// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Harness laws for the rectangle-arrangement walkthrough.
//!
//! The headline laws pin the lexicographic quality order through the real
//! acceptance path: aspect improvement at equal connection distance is accepted,
//! and no aspect improvement can buy back a single unit of connection distance. A
//! weighted-sum order would invert the second law, so these are red-able
//! against the mixing this design refuses.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use std::num::NonZeroU64;

use constraint_solver_example_lns_rectangles_hill_climbing::{
    MoveOneRectangle, Position, RectangleArrangement, RectangleMoveCandidate, RectangleQuality,
    RectangleRunConfiguration, Size, aspect_deviation, climb, conflicting_pairs,
    connection_distance,
};
use constraint_solver_lns::{
    AcceptanceOutcome as Outcome, AcceptancePolicy, ChangedValue, CountedWork, DeterministicRng,
    Engine, FeasibilityFirstScore, IterationBudget, LifecycleEvent, NoPolicy, Observers,
    OrderedValues, ProposalContext, ProposalData, ProposalMenu, Propose, RecordingRecorder,
    RelationEdge, RelationEdges, ReproducibleRng as _, RunSequence, StoppingRule, TerminalCause,
    TransactionOutcome, ViolationCount, advance_or_finish,
};

const fn budget(iterations: u64) -> NonZeroU64 {
    NonZeroU64::new(iterations).expect("test budgets are non-zero")
}

fn rng(seed: u64) -> DeterministicRng {
    DeterministicRng::new(seed)
}

const fn square(side: u32) -> Size {
    Size {
        width: side,
        height: side,
    }
}

const fn at(x: u32, y: u32) -> Position {
    Position { x, y }
}

/// Proposes the same fixed candidate every iteration.
struct ProposeFixed(Vec<Position>);

impl Propose<RectangleArrangement> for ProposeFixed {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, RectangleArrangement, Self::PolicyView>,
        menu: ProposalMenu<'menu, RectangleArrangement>,
    ) -> ProposalData<'menu, RectangleArrangement> {
        let assignments: Vec<(usize, Position)> = context
            .current()
            .state()
            .iter()
            .zip(&self.0)
            .enumerate()
            .filter_map(|(slot, (before, after))| (before != after).then_some((slot, *after)))
            .collect();
        let slots: Vec<_> = assignments.iter().map(|(slot, _)| *slot).collect();
        let Some(action) = menu
            .actions()
            .find(|action| action.evidence().slots() == slots)
        else {
            return menu
                .failed(
                    CountedWork(0),
                    constraint_solver_lns::PhaseFailure::new(
                        constraint_solver_lns::PhaseFailureCode::ProducerRejected,
                        u64::try_from(assignments.len()).unwrap_or(u64::MAX),
                    ),
                )
                .finish_empty();
        };
        let selection_used = CountedWork(action.ordinal().get().saturating_add(1));
        let selected = advance_or_finish!(menu.select(action, selection_used));
        let requested = selected.requested();
        let realized = OrderedValues::try_new(slots.clone()).expect("fixed slots are unique");
        let requested_to_realized = RelationEdges::try_new(
            slots
                .iter()
                .copied()
                .map(|slot| RelationEdge::new(slot, slot))
                .collect(),
            requested,
            &realized,
        )
        .expect("fixed candidate relation is exact");
        let realized_stage = advance_or_finish!(selected.realize(
            realized.clone(),
            requested_to_realized,
            CountedWork(1)
        ));
        let repair = advance_or_finish!(realized_stage.repair_constructed(CountedWork(1)));
        let attempted = advance_or_finish!(
            repair.attempt(RectangleMoveCandidate { assignments }, CountedWork(1))
        );
        let current = context.current();
        let changes: Vec<_> = slots
            .iter()
            .map(|slot| {
                ChangedValue::try_new(*slot, current.state()[*slot], self.0[*slot])
                    .expect("fixed candidate changes each selected slot")
            })
            .collect();
        let changed = OrderedValues::try_new(changes.clone()).expect("fixed changes are unique");
        let changed_to_realized = RelationEdges::try_new(
            changes
                .into_iter()
                .zip(slots)
                .map(|(change, slot)| RelationEdge::new(change, slot))
                .collect(),
            &changed,
            &realized,
        )
        .expect("fixed changed relation is exact");
        advance_or_finish!(attempted.materialize(
            self.0.clone(),
            changed,
            changed_to_realized,
            CountedWork(1)
        ))
        .propose_empty()
    }
}

/// Runs one iteration from `initial` against a fixed candidate and returns
/// the acceptance outcome.
fn outcome_of(
    problem: RectangleArrangement,
    initial: Vec<Position>,
    candidate: Vec<Position>,
) -> Outcome {
    let phase_work_budget = problem.phase_work_budget(1);
    let report = Engine::builder()
        .started(RunSequence::new().start_run(()))
        .problem(problem)
        .proposer(ProposeFixed(candidate))
        .observers(Observers::new(NoPolicy, RecordingRecorder::default()))
        .initial(initial)
        .budget(IterationBudget::iterations(budget(1)))
        .phase_work_budget(phase_work_budget)
        .rng(rng(1))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal();
    report
        .recorder()
        .events()
        .iter()
        .find_map(|event| {
            let LifecycleEvent::Transaction(transaction) = event else {
                return None;
            };
            let TransactionOutcome::Decided(decision) = &transaction.outcome else {
                return None;
            };
            Some(decision.acceptance)
        })
        .expect("a fixed candidate is always decided")
}

#[test]
fn evaluation_matches_known_layouts() {
    // Two 2x2 squares, connected, gap 0, target ratio 1:1.
    let problem = RectangleArrangement::new(
        vec![square(2), square(2)],
        vec![(0, 1)],
        square(40),
        0,
        (1, 1),
    );

    // Far apart: no conflict; doubled centers (2, 2) and (10, 2) are 8 apart.
    let apart = vec![at(0, 0), at(4, 0)];
    assert_eq!(conflicting_pairs(&problem, &apart), 0);
    assert_eq!(connection_distance(&problem, &apart), 8);
    // Bounding box 6 wide by 2 tall against 1:1: |6*1 - 2*1| = 4.
    assert_eq!(aspect_deviation(&problem, &apart), 4);

    // Overlapping and coincident placements conflict.
    assert_eq!(conflicting_pairs(&problem, &[at(0, 0), at(1, 1)]), 1);
    assert_eq!(conflicting_pairs(&problem, &[at(0, 0), at(0, 0)]), 1);

    // Touching edges are legal at gap 0 but violate a one-cell gap.
    let touching = vec![at(0, 0), at(2, 0)];
    assert_eq!(conflicting_pairs(&problem, &touching), 0);
    let gapped = RectangleArrangement::new(
        vec![square(2), square(2)],
        vec![(0, 1)],
        square(40),
        1,
        (1, 1),
    );
    assert_eq!(conflicting_pairs(&gapped, &touching), 1);

    // A square bounding box meets the 1:1 target exactly.
    assert_eq!(aspect_deviation(&problem, &[at(0, 0), at(4, 4)]), 0);
}

#[test]
fn aspect_improvement_at_equal_connection_distance_is_accepted() {
    // Three squares; only the first two are connected, so moving the third
    // changes the bounding box (aspect) while connection distance is untouched.
    let problem = RectangleArrangement::new(
        vec![square(2), square(2), square(2)],
        vec![(0, 1)],
        square(40),
        0,
        (1, 1),
    );
    let initial = vec![at(0, 0), at(4, 0), at(0, 8)];
    let candidate = vec![at(0, 0), at(4, 0), at(0, 4)];
    let before = problem.evaluate(&initial);
    let after = problem.evaluate(&candidate);
    assert_eq!(
        before.quality().connection_distance,
        after.quality().connection_distance,
        "the move must leave connection distance untouched for this law to bite",
    );
    assert!(after.quality().aspect_deviation < before.quality().aspect_deviation);

    assert_eq!(
        outcome_of(problem, initial, candidate),
        Outcome::NewBest,
        "at equal connection distance, better aspect must win",
    );
}

#[test]
fn aspect_improvement_cannot_buy_one_unit_of_connection_distance() {
    // The candidate nudges the connected square down one row (connection
    // distance 8 -> 10) while pulling the free third square in to square up
    // the bounding box (aspect deviation 16 -> 0). The aspect gain (16) is
    // deliberately LARGER in raw units than the connection loss (2), so an
    // equal-weight sum — or any mix favoring the bigger raw delta — would
    // accept this candidate; only the lexicographic order rejects it. That
    // asymmetry is what makes this law red-able against weighted mixing
    // (a cross-model review caught the earlier version, where the dominant
    // loss outweighed the subordinate gain and a plain sum also rejected).
    let problem = RectangleArrangement::new(
        vec![square(2), square(2), square(2)],
        vec![(0, 1)],
        square(40),
        0,
        (1, 1),
    );
    let initial = vec![at(0, 0), at(4, 0), at(0, 20)];
    let candidate = vec![at(0, 0), at(4, 1), at(0, 4)];
    let before = problem.evaluate(&initial);
    let after = problem.evaluate(&candidate);
    let connection_loss =
        after.quality().connection_distance - before.quality().connection_distance;
    let aspect_gain = before.quality().aspect_deviation - after.quality().aspect_deviation;
    assert!(
        connection_loss > 0,
        "the candidate must worsen the dominant field"
    );
    assert!(
        aspect_gain > connection_loss,
        "the subordinate gain must exceed the dominant loss in raw units, \
         or a plain sum would reject this candidate too and the law is vacuous",
    );

    assert_eq!(
        outcome_of(problem, initial, candidate),
        Outcome::Rejected,
        "no aspect improvement may buy back a worse connection distance",
    );
}

#[test]
fn an_immovable_draw_is_a_charged_pass_not_a_terminal() {
    // The single rectangle exactly fills the grid, so every draw has zero
    // alternative positions. That failure is per-draw semantics: the
    // operator must PASS (charged, visible, run continues to budget
    // exhaustion), never claim exhaustion and end the run. This branch is
    // this increment's headline reclassification; a regression back to the
    // run-ending behavior must go red here.
    let problem = RectangleArrangement::new(vec![square(4)], vec![], square(4), 0, (1, 1));
    let placement = vec![at(0, 0)];

    let current = constraint_solver_lns::RunSetupEvaluation::evaluate(&problem, placement)
        .into_parts()
        .0;
    let mut operator_rng = rng(5).fork("immovable-law");
    assert!(
        MoveOneRectangle::generate(&problem, &current, &mut operator_rng, 0).is_none(),
        "an immovable draw is a pass, not exhaustion",
    );

    let report = climb(
        problem,
        &rng(5),
        budget(4),
        RecordingRecorder::<RectangleRunConfiguration, RectangleArrangement>::default(),
    );
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 4);
    let transactions: Vec<_> = report
        .recorder()
        .events()
        .iter()
        .filter_map(|event| match event {
            LifecycleEvent::Transaction(transaction) => Some(transaction),
            LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
        })
        .collect();
    assert_eq!(transactions.len(), 4);
    assert!(
        transactions
            .iter()
            .all(|event| matches!(event.outcome, TransactionOutcome::Passed(_)))
    );
}

#[test]
fn feasibility_dominates_any_quality() {
    let perfect_quality = FeasibilityFirstScore::new(
        ViolationCount::new(1),
        RectangleQuality {
            connection_distance: 0,
            aspect_deviation: 0,
        },
    );
    let poor_quality = FeasibilityFirstScore::new(
        ViolationCount::new(0),
        RectangleQuality {
            connection_distance: u64::MAX,
            aspect_deviation: u64::MAX,
        },
    );
    assert!(
        poor_quality < perfect_quality,
        "a feasible layout beats an infeasible one regardless of quality",
    );
}

fn small_instance() -> RectangleArrangement {
    RectangleArrangement::new(
        vec![square(2), square(3), square(2), square(4)],
        vec![(0, 1), (1, 2), (2, 3)],
        Size {
            width: 20,
            height: 14,
        },
        1,
        (16, 9),
    )
}

#[test]
fn runs_are_deterministic_per_seed() {
    let run = |seed: u64| {
        climb(
            small_instance(),
            &rng(seed),
            budget(300),
            RecordingRecorder::<RectangleRunConfiguration, RectangleArrangement>::default(),
        )
    };
    let report_a = run(11);
    let report_b = run(11);
    assert_eq!(report_a.recorder().events(), report_b.recorder().events());
    assert_eq!(report_a.best.state(), report_b.best.state());
    assert_eq!(report_a.rng, report_b.rng);

    // Negative control: determinism above would pass vacuously if every run
    // were identical regardless of seed.
    let report_c = run(12);
    assert_ne!(report_a.recorder().events(), report_c.recorder().events());
}

/// Universal operator and oracle laws, searched by proptest.
#[path = "harness_laws/properties.rs"]
mod properties;
