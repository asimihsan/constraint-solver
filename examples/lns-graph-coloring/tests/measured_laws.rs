// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! What this fixture measured, pinned so it stays true or goes red.
//!
//! The headline is a stall that belongs to one *freeing rule*, not to an
//! instance: on the queen graph `Q(5)`, conflicted-k burns its whole
//! budget while random-k solves the identical instance from the identical
//! seed in 83 iterations. Q(5) is comfortably within reach — what fails
//! is one way of choosing which vertices to free.
//!
//! Alongside it, a reminder that reputation does not predict difficulty:
//! the Mycielskian family, built specifically to be hard to colour and
//! triangle-free by construction, falls to min-conflicts in single-digit
//! iterations under the same rule that stalls on the queen graph.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]
#![allow(
    clippy::default_numeric_fallback,
    reason = "every literal here is pinned by the u8 palette and usize vertex \
              parameters it feeds; per-literal suffixes would only add noise \
              to known-answer graphs"
)]

use constraint_solver_example_lns_graph_coloring::instances::{mycielski_ladder, queen};
use constraint_solver_example_lns_graph_coloring::{
    ColourConfiguration, GraphColouring, colour, instances::erdos_renyi, monochrome_start,
};
use constraint_solver_lns::{
    ConflictedK, DeterministicRng, Evaluation as _, LifecycleEvent, NoopRecorder, RandomK,
    RecordingRecorder, SelectFreed, TerminalCause,
};

type Recorder = RecordingRecorder<ColourConfiguration, GraphColouring>;

/// Runs one instance and reports whether it solved, and in how many
/// charged iterations.
fn run<S>(
    problem: GraphColouring,
    selector: S,
    destroy: usize,
    budget: u64,
    seed: u64,
) -> (bool, usize, u32)
where
    S: SelectFreed<GraphColouring>,
{
    let order = problem.graph().order();
    let report = colour()
        .problem(problem)
        .initial(monochrome_start(order))
        .selector(selector)
        .destroy_vertices(destroy)
        .iterations(budget)
        .seed(seed)
        .recorder(Recorder::default())
        .call();
    (
        matches!(report.cause, TerminalCause::TargetReached { .. }),
        usize::try_from(report.iterations).expect("example iteration counts fit usize"),
        report.best.evaluation().score().violations().get(),
    )
}

/// The law: the Mycielskian ladder solves almost instantly at its own
/// chromatic number, despite being the family constructed to make
/// colouring hard.
///
/// The construction raises the chromatic number while keeping the graph
/// triangle-free, which defeats colourings that look for the obvious
/// clique — but min-conflicts is not looking for one. What it needs is a
/// landscape it can descend, and this family provides one.
#[test]
fn the_mycielskian_family_falls_immediately() {
    let (grotzsch_solved, iterations, violations) = run(
        GraphColouring::new(mycielski_ladder(2), 4),
        ConflictedK,
        2,
        5_000,
        11,
    );
    assert!(grotzsch_solved, "the Grotzsch graph is 4-coloured");
    assert_eq!(violations, 0);
    assert_eq!(iterations, 5, "in a pinned five charged iterations");

    let (next_rung_solved, next_iterations, _) = run(
        GraphColouring::new(mycielski_ladder(3), 5),
        ConflictedK,
        2,
        5_000,
        11,
    );
    assert!(next_rung_solved, "and the next rung is 5-coloured");
    assert_eq!(next_iterations, 12, "in a pinned twelve");
}

/// The law: on the queen graph, conflicted-k stalls where random-k
/// solves — the freeing rule, not the budget, is what decides.
///
/// `Q(5)` is 5-colourable, so both arms are searching for something that
/// exists. Conflicted-k frees only from among the currently conflicted
/// vertices, and a near-feasible colouring has too few of them to reach
/// the exchange that would fix the last edges; random-k frees anywhere
/// and finds it in under a hundred iterations.
///
/// This is the same clamp the reactive-destroy work measured on declared
/// n-queens, arriving here from an unrelated problem family and an
/// unrelated instance generator. That independence is the point: it is
/// evidence about the freeing rule rather than about one fixture, and it
/// is the standing case for a structure-aware freeing rule that walks the
/// conflict graph instead of sampling the conflicted set.
#[test]
fn conflicted_k_stalls_where_random_k_solves() {
    // The stalling arms: the whole budget, and violations left over.
    for (destroy, remaining) in [(2_usize, 8_u32), (4, 6)] {
        let (solved, iterations, violations) = run(
            GraphColouring::new(queen(5), 5),
            ConflictedK,
            destroy,
            2_000,
            11,
        );
        assert!(!solved, "conflicted-k/{destroy} unexpectedly solved Q(5)");
        assert_eq!(iterations, 2_000, "and burned the whole budget");
        assert_eq!(violations, remaining, "stalling at a pinned distance");
    }

    // The solving arms: the same instance, the same seed, the same
    // budget — only the freeing rule differs.
    for (destroy, expected) in [(2_usize, 83_usize), (6, 381)] {
        let (solved, iterations, violations) = run(
            GraphColouring::new(queen(5), 5),
            RandomK,
            destroy,
            2_000,
            11,
        );
        assert!(solved, "random-k/{destroy} colours Q(5)");
        assert_eq!(violations, 0);
        assert_eq!(iterations, expected, "at a pinned iteration count");
    }
}

/// The law: a seeded random family behaves as a family — some instances
/// solve, some do not, and the split is stable across replays.
///
/// One instance can be lucky. A scan is how the fixture says something
/// about the configuration rather than about a single graph.
#[test]
fn the_random_family_splits_and_replays() {
    let scan = |colours: u8| {
        let mut solved = 0_u32;
        for seed in 0..20_u64 {
            let mut rng = DeterministicRng::new(seed);
            let graph = erdos_renyi(24, 25, &mut rng);
            let (reached, _, _) = run(
                GraphColouring::new(graph, colours),
                ConflictedK,
                2,
                1_000,
                seed,
            );
            if reached {
                solved += 1;
            }
        }
        solved
    };

    let solved = scan(5);
    assert_eq!(solved, scan(5), "the scan replays exactly");

    // A measured difficulty gradient, pinned: tightening the palette by
    // one colour at a time moves the family from mostly-solved to
    // almost-never. A scan reporting a single number could not show this,
    // and a family that always solved would prove the scan cannot fail.
    assert_eq!(scan(5), 13, "thirteen of twenty at five colours");
    assert_eq!(scan(4), 5, "five at four");
    assert_eq!(scan(3), 1, "one at three");
}

/// The law: colouring runs through the same one-way channel every other
/// fixture uses — a run observed by a no-op sink is bit-identical to one
/// observed by a recorder.
#[test]
fn observation_does_not_change_the_search() {
    let problem = GraphColouring::new(mycielski_ladder(2), 4);
    let order = problem.graph().order();
    let observed = colour()
        .problem(problem.clone())
        .initial(monochrome_start(order))
        .selector(ConflictedK)
        .destroy_vertices(2)
        .iterations(5_000)
        .seed(11)
        .recorder(Recorder::default())
        .call();
    let ignored = colour()
        .problem(problem)
        .initial(monochrome_start(order))
        .selector(ConflictedK)
        .destroy_vertices(2)
        .iterations(5_000)
        .seed(11)
        .recorder(NoopRecorder)
        .call();

    assert_eq!(observed.cause, ignored.cause);
    assert_eq!(observed.iterations, ignored.iterations);
    assert_eq!(observed.rng, ignored.rng, "identical draw sequences");
    assert_eq!(observed.best.state(), ignored.best.state());
    assert_eq!(
        observed
            .observers
            .recorder()
            .events()
            .iter()
            .filter(|event| matches!(event, LifecycleEvent::Start(_)))
            .count(),
        1,
        "and the run reported its start"
    );
}
