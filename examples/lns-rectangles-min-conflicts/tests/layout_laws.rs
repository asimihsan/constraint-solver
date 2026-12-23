// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws for the rectangle-layout walkthrough: the geometric evaluation
//! agrees with a brute-force oracle on an exhaustively enumerated tiny
//! instance, feasibility strictly dominates the aspect objective in the
//! live score, repaired positions come from the regenerated menus, and
//! the search demonstrably improves a scattered start.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]
#![allow(
    clippy::default_numeric_fallback,
    reason = "every literal's type is pinned by the Position and size tuple \
              parameters; per-literal suffixes would only add noise to the \
              known-answer geometry"
)]
#![allow(
    clippy::min_ident_chars,
    reason = "the oracle speaks plane geometry: a, b, x, y are its terms of art"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_example_lns_rectangles_min_conflicts::{
    AspectDistance, Position, RectangleLayout, RectangleSearchRequest, search, svg,
};
use constraint_solver_lns::{
    ConflictedK, DeclaredAction, DestroySize, DeterministicRng, Evaluation as _,
    MinConflictsProblem as _, MinConflictsRepair, MinConflictsWorkspace, NoopRecorder,
    Problem as _, RandomK, Repair, RepairResult, ReproducibleRng as _, RunSetupEvaluation,
    VariableId,
};

fn destroy(rectangles: usize) -> DestroySize {
    DestroySize::new(NonZeroUsize::new(rectangles).expect("test destroy sizes are non-zero"))
}

fn budget(iterations: u64) -> NonZeroU64 {
    NonZeroU64::new(iterations).expect("test budgets are non-zero")
}

fn two_squares() -> RectangleLayout {
    RectangleLayout::builder()
        .sizes(vec![(4, 4), (4, 4)])
        .gap(2)
        .target((1, 1))
        .build()
}

/// Brute-force oracle for the tiny instance: do two 4x4 squares at
/// these positions violate a gap of 2, and what is the bounding box's
/// aspect distance from 1:1? Written independently of the library's
/// geometry so the two can disagree.
fn oracle(a: Position, b: Position) -> (bool, i64) {
    let close = (a.0 - b.0).abs() < 4 + 2 && (a.1 - b.1).abs() < 4 + 2;
    let width = i64::from(a.0.max(b.0) - a.0.min(b.0)) + 4;
    let height = i64::from(a.1.max(b.1) - a.1.min(b.1)) + 4;
    (close, (width - height).abs())
}

#[test]
fn the_evaluation_agrees_with_the_oracle_on_every_tiny_board() {
    // Exhaustive, not sampled: every placement of two squares over a
    // 9x9 position grid (6561 boards) agrees with the independent
    // oracle on both the violation count and the exact aspect distance.
    let layout = two_squares();
    for ax in -4..5 {
        for ay in -4..5 {
            for bx in -4..5 {
                for by in -4..5 {
                    let state = vec![(ax, ay), (bx, by)];
                    let evaluation = layout.evaluate(&state);
                    let (close, aspect) = oracle((ax, ay), (bx, by));
                    assert_eq!(
                        evaluation.score().violations().get() == 1,
                        close,
                        "violation disagreement at {state:?}",
                    );
                    assert_eq!(
                        *evaluation.score().quality(),
                        AspectDistance(aspect),
                        "aspect disagreement at {state:?}",
                    );
                }
            }
        }
    }
}

#[test]
fn feasibility_strictly_dominates_the_aspect_objective() {
    // The live ranking, on real geometry: a feasible layout with a bad
    // aspect ratio outranks an overlapping layout with a perfect one —
    // no amount of aspect improvement can buy back one gap violation.
    let layout = two_squares();
    let feasible_lopsided = layout.evaluate(&[(0, 0), (20, 0)]);
    let overlapping_square = layout.evaluate(&[(0, 0), (1, 1)]);
    assert_eq!(*overlapping_square.score().quality(), AspectDistance(0));
    assert!(*feasible_lopsided.score().quality() > AspectDistance(0));
    assert!(feasible_lopsided.score() < overlapping_square.score());
}

#[test]
fn repaired_positions_come_from_the_regenerated_menu() {
    // Every position the repair assigns is a member of the menu it
    // regenerated from the pre-repair state — candidate slots beside the
    // other rectangles' current edges, or the held position — across
    // many seeds. Note the repair reassigns freed rectangles in slot
    // order, so later menus see earlier reassignments; the law
    // therefore frees one rectangle at a time.
    let layout = RectangleLayout::builder()
        .sizes(vec![(4, 4), (6, 2), (2, 8)])
        .gap(2)
        .target((1, 1))
        .build();
    for seed in 0..64 {
        let start = vec![(0, 0), (1, 1), (2, 2)];
        let current = RunSetupEvaluation::evaluate(&layout, start.clone())
            .into_parts()
            .0;
        let mut rng = DeterministicRng::new(seed).fork("menu-law");
        let repair = MinConflictsRepair::new(ConflictedK);
        let mut workspace: MinConflictsWorkspace<(), (i32, i32)> =
            <MinConflictsRepair<ConflictedK> as Repair<RectangleLayout>>::new_workspace(&repair);
        let requested = layout.requested_scope(&DeclaredAction {
            destroy: destroy(1),
        });
        let proposal = repair.repair(
            constraint_solver_lns::RepairContext {
                problem: &layout,
                current: &current,
                destroy: destroy(1),
                requested: &requested,
                rng: &mut rng,
            },
            &mut workspace,
        );
        let RepairResult::Candidate { materialized, .. } = proposal else {
            panic!("an overlapping start has conflicts, so the repair must move");
        };
        let next = materialized.state;
        for slot in 0..next.len() {
            if next[slot] != start[slot] {
                let mut menu = Vec::new();
                let id = u32::try_from(slot).expect("fixture sizes fit u32");
                layout.candidates(&start, VariableId(id), &mut menu);
                assert!(
                    menu.contains(&next[slot]),
                    "seed {seed}: slot {slot} took {:?}, not in its menu {menu:?}",
                    next[slot],
                );
            }
        }
    }
}

#[test]
fn runs_are_deterministic_per_seed() {
    let run = |seed: u64| {
        let layout = RectangleLayout::builder()
            .sizes(vec![(4, 4), (6, 2), (2, 8), (3, 3)])
            .gap(2)
            .target((16, 9))
            .build();
        let rng = DeterministicRng::new(seed);
        let start = layout.random_scatter(&mut rng.fork("scatter"));
        search(RectangleSearchRequest {
            problem: layout,
            initial: start,
            repair: MinConflictsRepair::new(ConflictedK),
            destroy_rectangles: NonZeroUsize::new(2).expect("nonzero destroy size"),
            iterations: budget(200),
            rng: rng.fork("search"),
            recorder: NoopRecorder,
        })
    };
    let first = run(11);
    let second = run(11);
    assert_eq!(first.best.state(), second.best.state());
    assert_eq!(first.rng, second.rng);

    // Negative control: another seed diverges.
    let third = run(12);
    assert_ne!(first.best.state(), third.best.state());
}

#[test]
fn the_search_improves_a_scattered_start_to_feasibility() {
    // End to end on a pinned seed: under random-k destroys the search
    // strictly improves its own random start and reaches a gap-free
    // layout — the live-ranking proof that the conflict-source +
    // regenerated-menu composition actually searches. Random-k, not
    // conflicted-k, because the aspect objective can only improve while
    // the repair keeps proposing: conflicted-k passes the moment the
    // layout is feasible (the law below pins that stall).
    let layout = RectangleLayout::builder()
        .sizes(vec![(18, 10), (12, 12), (10, 16), (14, 8), (8, 8)])
        .gap(2)
        .target((16, 9))
        .build();
    let rng = DeterministicRng::new(0);
    let start = layout.random_scatter(&mut rng.fork("scatter"));
    let initial = layout.evaluate(&start).score();
    let report = search(RectangleSearchRequest {
        problem: layout,
        initial: start,
        repair: MinConflictsRepair::new(RandomK),
        destroy_rectangles: NonZeroUsize::new(2).expect("nonzero destroy size"),
        iterations: budget(2_000),
        rng: rng.fork("search"),
        recorder: NoopRecorder,
    });
    let final_score = report.best.score();
    assert!(final_score < initial, "the search must beat its own start");
    assert_eq!(
        final_score.violations().get(),
        0,
        "seed 0 must reach a gap-free layout",
    );
}

#[test]
fn conflicted_destroys_stall_the_soft_objective_at_feasibility() {
    // The designed limit of the min-conflicts composition, pinned: on a
    // feasible layout conflicted-k has nothing to free, every iteration
    // passes, and the aspect objective never moves again — quality
    // progress under this composition rides on conflict repair. This is
    // the recorded motivation for quality-directed destroys, not a bug.
    let layout = two_squares();
    let feasible = vec![(0, 0), (20, 0)];
    let initial = layout.evaluate(&feasible).score();
    assert!(*initial.quality() > AspectDistance(0), "start is lopsided");
    let report = search(RectangleSearchRequest {
        problem: layout,
        initial: feasible.clone(),
        repair: MinConflictsRepair::new(ConflictedK),
        destroy_rectangles: NonZeroUsize::new(1).expect("nonzero destroy size"),
        iterations: budget(100),
        rng: DeterministicRng::new(4).fork("stall-law"),
        recorder: NoopRecorder,
    });
    assert_eq!(report.best.state(), &feasible);
    assert_eq!(report.iterations, 100, "passes are charged, not free");
}

#[test]
fn the_svg_names_every_rectangle_once() {
    let layout = two_squares();
    let rendered = svg(&layout, &[(0, 0), (10, 0)]);
    assert!(rendered.starts_with("<svg xmlns"));
    assert_eq!(rendered.matches("<rect ").count(), 2);
    // Both rectangles by their own coordinates — a renderer that drew
    // one twice and dropped the other would still count two.
    assert!(rendered.contains("x=\"0\" y=\"0\" width=\"4\" height=\"4\""));
    assert!(rendered.contains("x=\"10\" y=\"0\" width=\"4\" height=\"4\""));
    assert!(rendered.ends_with("</svg>\n"));
}

#[test]
fn the_evaluation_agrees_with_an_unequal_asymmetric_oracle() {
    // The first exhaustive law's squares-and-1:1 symmetry could conceal
    // width/height transpositions; this companion enumerates unequal
    // rectangles (3x5 and 4x2), an asymmetric 2:3 target, and positions
    // straddling every gap boundary, against an independently written
    // oracle.
    let layout = RectangleLayout::builder()
        .sizes(vec![(3, 5), (4, 2)])
        .gap(2)
        .target((2, 3))
        .build();
    for ax in -6..7 {
        for ay in -6..7 {
            for bx in -6..7 {
                for by in -6..7 {
                    let state = vec![(ax, ay), (bx, by)];
                    let evaluation = layout.evaluate(&state);
                    // Independent oracle: separation must reach the gap
                    // on some axis, sizes NOT interchangeable.
                    let apart_x = bx - ax >= 3 + 2 || ax - bx >= 4 + 2;
                    let apart_y = by - ay >= 5 + 2 || ay - by >= 2 + 2;
                    let close = !(apart_x || apart_y);
                    let width = i64::from((ax + 3).max(bx + 4) - ax.min(bx));
                    let height = i64::from((ay + 5).max(by + 2) - ay.min(by));
                    let aspect = (width * 3 - height * 2).abs();
                    assert_eq!(
                        evaluation.score().violations().get() == 1,
                        close,
                        "violation disagreement at {state:?}",
                    );
                    assert_eq!(
                        *evaluation.score().quality(),
                        AspectDistance(aspect),
                        "aspect disagreement at {state:?}",
                    );
                }
            }
        }
    }
}

#[test]
fn conflicts_name_exactly_the_overlapping_pairs() {
    // Three rectangles, one overlap: the conflict set carries exactly
    // the offending pair's scope — not a count that happens to match.
    let layout = RectangleLayout::builder()
        .sizes(vec![(4, 4), (4, 4), (4, 4)])
        .gap(2)
        .target((1, 1))
        .build();
    let state = vec![(0, 0), (2, 0), (40, 40)];
    let evaluation = layout.evaluate(&state);
    let scopes: Vec<Vec<u32>> = evaluation
        .conflicts()
        .conflicts()
        .iter()
        .map(|conflict| conflict.scope().iter().map(|variable| variable.0).collect())
        .collect();
    assert_eq!(scopes, vec![vec![0, 1]]);
}

#[test]
fn probes_and_evaluation_agree_on_incidence() {
    // The trait's consistency law on real geometry: the incident-overlap
    // probe equals the incidence the evaluation derives, for every
    // rectangle over many scattered states.
    let layout = RectangleLayout::builder()
        .sizes(vec![(4, 4), (6, 2), (2, 8), (3, 3)])
        .gap(2)
        .target((16, 9))
        .build();
    let mut scratch = Vec::new();
    for seed in 0..32 {
        let state = layout.random_scatter(&mut DeterministicRng::new(seed).fork("scatter"));
        let evaluation = layout.evaluate(&state);
        for id in 0..4 {
            let variable = VariableId(id);
            assert_eq!(
                layout.conflicts_incident_to(&state, variable, &mut scratch),
                evaluation.conflicts().incidence(variable),
                "seed {seed}: probe/evaluation divergence for rectangle {id}",
            );
        }
    }
}

#[test]
fn identical_states_yield_identical_menus() {
    // Menu order and content are part of the replay contract; a menu
    // that secretly depended on anything but the state would break it.
    // Negative control: moving another rectangle changes the menu.
    let layout = RectangleLayout::builder()
        .sizes(vec![(4, 4), (6, 2), (2, 8)])
        .gap(2)
        .target((1, 1))
        .build();
    let state = vec![(0, 0), (10, 0), (0, 10)];
    let mut first = Vec::new();
    let mut second = Vec::new();
    layout.candidates(&state, VariableId(0), &mut first);
    layout.candidates(&state, VariableId(0), &mut second);
    assert_eq!(first, second);
    assert_ne!(first, Vec::<(i32, i32)>::new());

    let moved = vec![(0, 0), (12, 0), (0, 10)];
    let mut third = Vec::new();
    layout.candidates(&moved, VariableId(0), &mut third);
    assert_ne!(first, third);
}

#[test]
fn conflicted_destroys_reach_feasibility_at_the_runner_scale() {
    // End to end in the executable's own configuration — conflicted-k,
    // destroy two — from a heavily overlapping start on a pinned seed:
    // the search reaches a gap-free layout.
    let layout = RectangleLayout::builder()
        .sizes(vec![(18, 10), (12, 12), (10, 16), (14, 8), (8, 8)])
        .gap(2)
        .target((16, 9))
        .build();
    let start = vec![(0, 0); 5];
    let report = search(RectangleSearchRequest {
        problem: layout,
        initial: start,
        repair: MinConflictsRepair::new(ConflictedK),
        destroy_rectangles: NonZeroUsize::new(2).expect("nonzero destroy size"),
        iterations: budget(2_000),
        rng: DeterministicRng::new(3).fork("runner-config-law"),
        recorder: NoopRecorder,
    });
    assert_eq!(
        report.best.score().violations().get(),
        0,
        "seed 3 must reach a gap-free layout under the runner's configuration",
    );
}
