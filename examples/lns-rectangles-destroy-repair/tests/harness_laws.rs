// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Harness laws for the destroy/repair rectangle walkthrough.
//!
//! The headline laws: the repair never worsens feasibility (kept rectangles
//! are untouched and freed ones re-enter conflict-free, so the conflict
//! count is monotone non-increasing); repair failure on a crowded grid is
//! a charged, visible pass rather than the end of the run; a repair's RNG
//! consumption is independent of placement outcome (the replay contract);
//! and the repair actually pulls connected clusters together.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_example_lns_rectangles_destroy_repair::{
    RelocateTowardPartners, RelocateWithFallback, solve, solve_with,
};
use constraint_solver_example_lns_rectangles_hill_climbing::{
    Position, RectangleArrangement, RectangleMoveAction, Size, climb, conflicting_pairs,
    connection_distance,
};
use constraint_solver_lns::{
    DestroySize, DeterministicRng, LifecycleEvent, NoopRecorder, Problem as _, RandomK,
    RecordingRecorder, Repair as _, RepairResult, ReproducibleRng as _, RunSetupEvaluation,
    TerminalCause, TransactionOutcome,
};

#[path = "harness_laws/contrast.rs"]
mod contrast;

const fn budget(iterations: u64) -> NonZeroU64 {
    NonZeroU64::new(iterations).expect("test budgets are non-zero")
}

fn destroy(rectangles: usize) -> DestroySize {
    DestroySize::new(NonZeroUsize::new(rectangles).expect("test destroy sizes are non-zero"))
}

fn rng(seed: u64) -> DeterministicRng {
    DeterministicRng::new(seed)
}

fn candidate(
    result: RepairResult<RectangleArrangement>,
) -> Option<Vec<constraint_solver_example_lns_rectangles_hill_climbing::Position>> {
    match result {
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
}

fn requested(
    problem: &RectangleArrangement,
    destroy: DestroySize,
) -> constraint_solver_lns::OrderedValues<usize> {
    let slots = (0..destroy.get().min(problem.sizes().len())).collect();
    let action = RectangleMoveAction::try_new(destroy, slots)
        .expect("contiguous requested slots are unique");
    problem.requested_scope(&action)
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

/// The runner's hub-with-two-chains instance, duplicated here so the pinned
/// seeds below stay meaningful if the runner's constants drift.
fn hub_instance() -> RectangleArrangement {
    let sizes = vec![
        Size {
            width: 6,
            height: 4,
        },
        Size {
            width: 4,
            height: 3,
        },
        Size {
            width: 4,
            height: 3,
        },
        Size {
            width: 5,
            height: 3,
        },
        Size {
            width: 3,
            height: 2,
        },
        Size {
            width: 3,
            height: 2,
        },
        Size {
            width: 4,
            height: 2,
        },
        Size {
            width: 2,
            height: 2,
        },
    ];
    let connections = vec![(0, 1), (0, 2), (0, 3), (1, 4), (2, 5), (3, 6), (6, 7)];
    RectangleArrangement::new(
        sizes,
        connections,
        Size {
            width: 40,
            height: 24,
        },
        1,
        (16, 9),
    )
}

#[test]
fn repair_failure_passes_visibly_instead_of_ending_the_run() {
    // Three 2x2 squares on a 4x2 grid: after the first freed square takes
    // the center, no conflict-free position remains for the second, so
    // every repair attempt fails. Failure is per-draw, so each attempt is
    // a charged, visible pass — the run burns its whole budget in plain
    // sight and ends in ordinary budget exhaustion, never in the
    // exhaustion terminal (which would claim no draw could ever succeed).
    let crowded = RectangleArrangement::new(
        vec![square(2), square(2), square(2)],
        vec![],
        Size {
            width: 4,
            height: 2,
        },
        0,
        (1, 1),
    );
    let report = solve(
        crowded,
        destroy(3),
        &rng(7),
        budget(50),
        RecordingRecorder::default(),
    );
    let transactions: Vec<_> = report
        .recorder()
        .events()
        .iter()
        .filter_map(|event| match event {
            LifecycleEvent::Transaction(transaction) => Some(transaction),
            LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
        })
        .collect();

    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 50);
    assert_eq!(
        transactions.len(),
        50,
        "every failed attempt must be charged and visible"
    );
    assert!(
        transactions
            .iter()
            .all(|event| matches!(event.outcome, TransactionOutcome::Passed(_)))
    );
}

#[test]
fn repair_draw_count_is_independent_of_placement_outcome() {
    // The replay contract: a repair's RNG consumption is a function of the
    // rectangle count and destroy size, never of whether placement
    // succeeds. Same seed, same count, same destroy — one roomy instance
    // (placement succeeds) and one crowded instance (placement passes) —
    // must leave the stream at the identical position. An RNG draw added
    // to the placement scan would break replay; this law makes that loud.
    let roomy = RectangleArrangement::new(
        vec![square(2), square(2), square(2)],
        vec![],
        square(30),
        0,
        (1, 1),
    );
    let crowded = RectangleArrangement::new(
        vec![square(2), square(2), square(2)],
        vec![],
        Size {
            width: 4,
            height: 2,
        },
        0,
        (1, 1),
    );

    let draws_after = |problem: RectangleArrangement| {
        let report = solve(
            problem,
            destroy(3),
            &rng(21),
            budget(1),
            RecordingRecorder::default(),
        );
        let succeeded = report.recorder().events().iter().any(|event| {
            matches!(
                event,
                LifecycleEvent::Transaction(transaction)
                    if matches!(transaction.outcome, TransactionOutcome::Decided(_))
            )
        });
        (report.rng.draws, succeeded)
    };

    let (roomy_draws, roomy_succeeded) = draws_after(roomy);
    let (crowded_draws, crowded_succeeded) = draws_after(crowded);

    assert!(
        roomy_succeeded,
        "the roomy instance must exercise the success path"
    );
    assert!(
        !crowded_succeeded,
        "the crowded instance must exercise the pass path"
    );
    assert_eq!(
        roomy_draws, crowded_draws,
        "RNG consumption must not depend on placement outcome",
    );
}

#[test]
fn fallback_reverts_the_whole_move_when_home_is_taken() {
    // Two 2x2 squares exactly tile a 4x2 grid; freeing both, the first is
    // greedily placed at x = 1 (nearest the grid center), which blocks the
    // second's only spots AND both original homes. The fallback ladder
    // bottoms out: the whole move reverts and the unchanged layout comes
    // back as a charged no-op candidate — never a pass. Symmetric squares
    // make this deterministic under every reservoir order.
    let problem = RectangleArrangement::new(
        vec![square(2), square(2)],
        vec![],
        Size {
            width: 4,
            height: 2,
        },
        0,
        (1, 1),
    );
    let tiled = vec![at(0, 0), at(2, 0)];
    let current = RunSetupEvaluation::evaluate(&problem, tiled.clone())
        .into_parts()
        .0;

    let mut rng = rng(11).fork("revert-law");
    let repair = RelocateWithFallback::new(RandomK);
    let mut workspace = repair.new_workspace();
    let size = destroy(2);
    let request = requested(&problem, size);
    let proposal = repair.repair(
        constraint_solver_lns::RepairContext {
            problem: &problem,
            current: &current,
            destroy: size,
            requested: &request,
            rng: &mut rng,
        },
        &mut workspace,
    );
    let RepairResult::Candidate { materialized, .. } = proposal else {
        panic!("the fallback repair must produce a candidate, never pass or exhaust");
    };
    let next = materialized.state;
    assert_eq!(
        next, tiled,
        "a fully blocked move must revert to the original layout"
    );
}

#[test]
fn repair_pulls_a_connected_pair_together() {
    // Two connected squares far apart on a big grid; freeing one (destroy 1)
    // must strictly reduce connection distance, whichever one is freed.
    let problem = RectangleArrangement::new(
        vec![square(2), square(2)],
        vec![(0, 1)],
        square(30),
        0,
        (1, 1),
    );
    let spread = vec![at(0, 0), at(20, 20)];
    let current = RunSetupEvaluation::evaluate(&problem, spread.clone())
        .into_parts()
        .0;
    let before = connection_distance(&problem, &spread);

    let mut rng = rng(3).fork("pull-law");
    let repair = RelocateTowardPartners::new(RandomK);
    let mut workspace = repair.new_workspace();
    let size = destroy(1);
    let request = requested(&problem, size);
    let next = candidate(repair.repair(
        constraint_solver_lns::RepairContext {
            problem: &problem,
            current: &current,
            destroy: size,
            requested: &request,
            rng: &mut rng,
        },
        &mut workspace,
    ))
    .expect("a huge empty grid always has a conflict-free position");
    assert!(
        connection_distance(&problem, &next) < before,
        "re-placing either endpoint near its partner must shorten the connection",
    );
    assert_eq!(conflicting_pairs(&problem, &next), 0);
}

#[test]
fn lns_beats_hill_climbing_on_pinned_seeds() {
    // Pinned from the runner scan (verified at authoring time; across 20
    // seeds the lexicographic split was lns better on 19, worse on 1):
    // destroy/repair ends at a strictly better score than hill climbing on
    // the same seed and budget.
    for seed in [15_u64, 17, 19] {
        let climb_report = climb(hub_instance(), &rng(seed), budget(4_000), NoopRecorder);
        let lns_report = solve(
            hub_instance(),
            destroy(2),
            &rng(seed),
            budget(4_000),
            NoopRecorder,
        );
        assert!(
            lns_report.best.score() < climb_report.best.score(),
            "seed {seed}: lns must end lexicographically better than hill climbing",
        );
    }
}

#[test]
fn oversized_destroy_through_the_engine_completes_the_budget() {
    // Destroy far larger than the rectangle count, driven through the FULL
    // solve()/Engine/DestroySchedule path (previously only Repair::repair
    // was exercised directly — a residual three reviewers converged on).
    // On a roomy grid the destroy-everything repair always succeeds, so the
    // run must end in budget exhaustion, never abstention, and the clamp
    // must hold through the whole stack.
    let roomy = RectangleArrangement::new(
        vec![square(2), square(2), square(2)],
        vec![(0, 1), (1, 2)],
        square(30),
        0,
        (1, 1),
    );
    let report = solve(roomy, destroy(64), &rng(5), budget(20), NoopRecorder);
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 20);
}

#[test]
fn repair_fixes_a_conflicting_start() {
    // Success witness from an INFEASIBLE start: the monotone-feasibility
    // property alone could pass vacuously if every generated repair
    // passed, so this KAT pins that the Candidate branch is real and that a
    // repair actually removes a conflict (a cross-model review gap).
    let problem = RectangleArrangement::new(
        vec![square(2), square(2)],
        vec![(0, 1)],
        square(30),
        0,
        (1, 1),
    );
    let overlapping = vec![at(0, 0), at(1, 1)];
    assert_eq!(conflicting_pairs(&problem, &overlapping), 1);
    let current = RunSetupEvaluation::evaluate(&problem, overlapping)
        .into_parts()
        .0;

    let mut rng = rng(9).fork("witness-law");
    let repair = RelocateTowardPartners::new(RandomK);
    let mut workspace = repair.new_workspace();
    let size = destroy(1);
    let request = requested(&problem, size);
    let next = candidate(repair.repair(
        constraint_solver_lns::RepairContext {
            problem: &problem,
            current: &current,
            destroy: size,
            requested: &request,
            rng: &mut rng,
        },
        &mut workspace,
    ))
    .expect("a roomy grid always has a conflict-free position");
    assert_eq!(
        conflicting_pairs(&problem, &next),
        0,
        "re-placing either overlapping rectangle must clear the conflict",
    );
}

#[test]
fn runs_are_deterministic_per_seed() {
    let run = |seed: u64| {
        solve(
            hub_instance(),
            destroy(2),
            &rng(seed),
            budget(300),
            RecordingRecorder::default(),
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

#[path = "harness_laws/properties.rs"]
mod properties;
