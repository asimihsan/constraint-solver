// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of fixed-`k` graph colouring through the conflict-source entry.
//!
//! The evaluation is checked against exhaustive enumeration on instances
//! small enough to enumerate, and against known chromatic numbers on
//! instances built to have them. The generators are pinned so every
//! measured claim below is reproducible from the seed alone.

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

use constraint_solver_example_lns_graph_coloring::instances::{
    complete, cycle, erdos_renyi, mycielski_chromatic_number, mycielski_ladder, queen,
};
use constraint_solver_example_lns_graph_coloring::{
    Colour, Graph, GraphColouring, colour, monochrome_start,
};
use constraint_solver_lns::{
    ConflictedK, DeterministicRng, Evaluation as _, MinConflictsProblem as _, NoopRecorder,
    TerminalCause, VariableId,
};

/// Every colouring of a graph with `colours` colours, in odometer order.
fn all_colourings(order: usize, colours: Colour) -> impl Iterator<Item = Vec<Colour>> {
    let total = u64::from(colours)
        .checked_pow(u32::try_from(order).expect("tiny fixtures"))
        .expect("the enumerated space stays small");
    (0..total).map(move |index| {
        let mut remaining = index;
        let mut state = Vec::with_capacity(order);
        for _ in 0..order {
            let digit = u8::try_from(remaining.rem_euclid(u64::from(colours)))
                .expect("a digit fits a colour");
            state.push(digit);
            remaining = remaining
                .checked_div(u64::from(colours))
                .expect("a nonempty palette admits an odometer digit");
        }
        state
    })
}

/// Counts monochromatic edges directly from the edge list — the
/// independent oracle, sharing no code with the problem's own evaluation.
fn monochromatic_edges(graph: &Graph, state: &[Colour]) -> u32 {
    let count = graph
        .edges()
        .iter()
        .filter(|(left, right)| state[*left] == state[*right])
        .count();
    u32::try_from(count).expect("tiny fixtures")
}

/// The law: the evaluation agrees with an independent recount on every
/// colouring of a small graph — all of them, not a sample.
///
/// The oracle counts monochromatic edges from the edge list without
/// touching `ConflictSet`, so an error in conflict construction cannot
/// hide behind the same mistake on both sides.
#[test]
fn the_evaluation_agrees_with_exhaustive_enumeration() {
    // The 5-cycle: 3-chromatic, small enough to enumerate at 3 colours
    // (243 states) and structured enough that many of them conflict.
    let graph = cycle(5);
    let problem = GraphColouring::new(graph.clone(), 3);

    let mut feasible = 0_u32;
    let mut examined = 0_u32;
    for state in all_colourings(graph.order(), 3) {
        let violations = problem.evaluate(&state).score().violations().get();
        assert_eq!(
            violations,
            monochromatic_edges(&graph, &state),
            "state {state:?} was scored differently by the two counts"
        );
        examined += 1;
        if violations == 0 {
            feasible += 1;
        }
    }

    assert_eq!(examined, 243, "every colouring was examined");
    // Non-vacuity: the space must contain both feasible and infeasible
    // colourings, or agreement is agreement about one answer.
    assert!(feasible > 0, "the 5-cycle is 3-colourable");
    assert!(feasible < examined, "and not every colouring is proper");
    assert_eq!(feasible, 30, "the measured count of proper 3-colourings");
}

/// The law: the incidence probe agrees with the evaluation's own conflict
/// set, on every colouring of a small graph and for every vertex.
///
/// These are two different walks — the probe follows one vertex's
/// neighbours, the evaluation follows the whole edge list — and the
/// repair's choice of value depends on them agreeing.
#[test]
fn the_probe_agrees_with_the_conflict_set() {
    let graph = complete(4);
    let problem = GraphColouring::new(graph.clone(), 2);
    let mut scratch = Vec::new();
    let mut probed_any = false;

    for state in all_colourings(graph.order(), 2) {
        let evaluation = problem.evaluate(&state);
        for vertex in 0..graph.order() {
            let id = VariableId(u32::try_from(vertex).expect("tiny fixtures"));
            let probed = problem.conflicts_incident_to(&state, id, &mut scratch);
            let from_conflicts = evaluation.conflicts().incidence(id);
            assert_eq!(
                probed, from_conflicts,
                "vertex {vertex} disagreed on state {state:?}"
            );
            if probed > 0 {
                probed_any = true;
            }
        }
    }
    assert!(probed_any, "the fixture must produce incident conflicts");
}

/// The law: the palette is the whole menu, for every vertex and every
/// state — colouring withholds no colour from any vertex.
///
/// This fixture is the one whose menus are *static*, unlike the geometric
/// fixtures whose menus regenerate from neighbours. The seam serves both.
#[test]
fn every_vertex_sees_the_whole_palette() {
    let problem = GraphColouring::new(cycle(4), 3);
    let mut menu = Vec::new();
    for state in all_colourings(4, 3).take(20) {
        for vertex in 0..4 {
            menu.clear();
            problem.candidates(
                &state,
                VariableId(u32::try_from(vertex).expect("tiny fixtures")),
                &mut menu,
            );
            assert_eq!(menu, vec![0, 1, 2], "vertex {vertex} on state {state:?}");
        }
    }
}

/// The law: the Mycielskian ladder's chromatic number is what the
/// construction promises — `k` colours suffice and `k - 1` do not.
///
/// The lower bound is the load-bearing half. A solver failing to find a
/// `(k-1)`-colouring proves nothing on its own, so the bound comes from
/// exhaustive enumeration at a size where that is affordable: the
/// 5-cycle (step 1) has no proper 2-colouring at all, and every colouring
/// is checked to confirm it.
#[test]
fn the_mycielskian_ladder_has_the_chromatic_number_it_claims() {
    assert_eq!(mycielski_chromatic_number(0), 2);
    assert_eq!(mycielski_chromatic_number(1), 3);
    assert_eq!(mycielski_chromatic_number(2), 4);

    // Step 1 is the 5-cycle, up to relabelling: five vertices, five edges.
    let step_one = mycielski_ladder(1);
    assert_eq!(step_one.order(), 5);
    assert_eq!(step_one.edges().len(), 5);

    // The lower bound, by exhaustion: no proper 2-colouring exists.
    let two = GraphColouring::new(step_one.clone(), 2);
    assert!(
        all_colourings(step_one.order(), 2).all(|state| two
            .evaluate(&state)
            .score()
            .violations()
            .get()
            > 0),
        "an odd cycle has no proper 2-colouring"
    );
    // The upper bound, by exhibition: a proper 3-colouring exists.
    let three = GraphColouring::new(step_one.clone(), 3);
    assert!(
        all_colourings(step_one.order(), 3).any(|state| three
            .evaluate(&state)
            .score()
            .violations()
            .get()
            == 0),
        "and it is 3-colourable"
    );

    // Step 2 is the Grötzsch graph: 11 vertices, 20 edges, 4-chromatic,
    // and triangle-free — the property the construction preserves.
    let grotzsch = mycielski_ladder(2);
    assert_eq!(grotzsch.order(), 11);
    assert_eq!(grotzsch.edges().len(), 20);
    assert!(
        !has_triangle(&grotzsch),
        "the Mycielskian construction preserves triangle-freeness"
    );
}

/// Whether any three mutually adjacent vertices exist.
fn has_triangle(graph: &Graph) -> bool {
    graph.edges().iter().any(|(left, right)| {
        graph
            .neighbours(*left)
            .iter()
            .any(|shared| graph.neighbours(*right).contains(shared))
    })
}

/// The law: the queen graph carries the n-queens structure — a proper
/// `side`-colouring of it is a partition of the board into `side`
/// non-attacking placements.
#[test]
fn the_queen_graph_has_the_shape_it_claims() {
    let board = queen(5);
    assert_eq!(board.order(), 25, "one vertex per square");
    // The corner square (0, 0) attacks its row, its column, and one
    // diagonal: 4 + 4 + 4 distinct squares.
    assert_eq!(board.neighbours(0).len(), 12);
    // The centre square (2, 2) attacks along both diagonals fully.
    let centre = 2 * 5 + 2;
    assert_eq!(board.neighbours(centre).len(), 16);
}

/// The law: a generated random graph is a pure function of its seed, and
/// different seeds genuinely differ.
#[test]
fn generated_instances_replay_and_differ() {
    let build = |seed: u64| {
        let mut rng = DeterministicRng::new(seed);
        erdos_renyi(24, 50, &mut rng)
    };
    assert_eq!(build(7), build(7), "one seed, one graph");
    assert_ne!(build(7), build(8), "different seeds, different graphs");
    // Non-vacuity: the density knob must actually produce edges.
    assert!(build(7).edges().len() > 100, "a 50% graph on 24 vertices");
}

/// The law: the search solves an instance whose answer is known by
/// construction, at exactly its chromatic number.
///
/// The Grötzsch graph is 4-chromatic and triangle-free, so this is not a
/// case that greedy colouring falls into by accident.
#[test]
fn the_search_colours_the_grotzsch_graph_at_its_chromatic_number() {
    let graph = mycielski_ladder(2);
    let report = colour()
        .problem(GraphColouring::new(graph.clone(), 4))
        .initial(monochrome_start(graph.order()))
        .selector(ConflictedK)
        .destroy_vertices(2)
        .iterations(2_000)
        .seed(11)
        .recorder(NoopRecorder)
        .call();

    assert!(
        matches!(report.cause, TerminalCause::TargetReached { .. }),
        "four colours suffice, and the search found a proper colouring"
    );
    let colouring = report.best.state();
    assert_eq!(monochromatic_edges(&graph, colouring), 0);
    // Every colour class is an independent set, which is the same claim
    // read the other way round.
    for colour in 0..4 {
        let class = GraphColouring::colour_class(colouring, colour);
        for (index, &vertex) in class.iter().enumerate() {
            for &other in &class[index + 1..] {
                assert!(
                    !graph.neighbours(vertex).contains(&other),
                    "colour {colour} class contains adjacent vertices"
                );
            }
        }
    }
}
