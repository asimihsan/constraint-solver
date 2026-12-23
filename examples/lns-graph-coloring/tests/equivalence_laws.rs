// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The law that the two entry points are two routes to one search.
//!
//! A caller can state a finite-domain problem two ways: declare variables,
//! domains, and ⟨scope, test⟩ constraints and let the library derive the
//! conflicts, or implement the conflict-source contract and supply them.
//! The library promises the choice is about which fits your domain, not
//! about what the search then does.
//!
//! That promise is only worth something if it is checked. These laws run
//! one instance both ways under one configuration and demand the
//! trajectories match event for event — including the random draws, which
//! is the strict form: two searches that merely reached the same answer
//! could still be different searches.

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
    cycle, erdos_renyi, mycielski_ladder, queen,
};
use constraint_solver_example_lns_graph_coloring::{
    Colour, GraphColouring, colour, monochrome_start,
};
use constraint_solver_lns::{
    AcceptanceOutcome, ConflictedK, CspProblem, DestroySize, DeterministicRng, EvaluatedState,
    LegalVariables, LifecycleEvent, LifecycleEventFor, NoQuality, Problem, RandomK,
    RecordingRecorder, RelatedVariables as _, RngEvidence, SelectFreed, TransactionOutcome,
    VariableId,
};

#[derive(Clone, Copy)]
enum Selection {
    Random,
    Conflicted,
}

impl<P> SelectFreed<P> for Selection
where
    P: Problem,
    RandomK: SelectFreed<P, Workspace = ()>,
    ConflictedK: SelectFreed<P, Workspace = ()>,
{
    type Workspace = ();

    fn select(
        &self,
        problem: &P,
        current: &EvaluatedState<P>,
        legal: LegalVariables<'_>,
        destroy: DestroySize,
        rng: &mut DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        match self {
            Self::Random => {
                RandomK.select(problem, current, legal, destroy, rng, &mut (), selected);
            }
            Self::Conflicted => {
                ConflictedK.select(problem, current, legal, destroy, rng, &mut (), selected);
            }
        }
    }
}

/// One run of each route over the same instance, returning what a
/// trajectory comparison needs.
struct BothRoutes {
    direct: Vec<TrajectoryRow>,
    declared: Vec<TrajectoryRow>,
    direct_rng: RngEvidence,
    declared_rng: RngEvidence,
    direct_best: Vec<Colour>,
    declared_best: Vec<Colour>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TrajectoryRow {
    candidate: constraint_solver_lns::FeasibilityFirstScore<NoQuality>,
    current: Vec<Colour>,
    best: constraint_solver_lns::FeasibilityFirstScore<NoQuality>,
    outcome: AcceptanceOutcome,
}

fn trajectory<Configuration, P>(
    events: &[LifecycleEventFor<Configuration, P>],
) -> Vec<TrajectoryRow>
where
    P: Problem<StateKey = Vec<Colour>, Quality = NoQuality>,
{
    events
        .iter()
        .filter_map(|event| {
            let LifecycleEvent::Transaction(transaction) = event else {
                return None;
            };
            let TransactionOutcome::Decided(decision) = &transaction.outcome else {
                return None;
            };
            Some(TrajectoryRow {
                candidate: decision.candidate_score,
                current: decision.current.key.clone(),
                best: decision.best_score,
                outcome: decision.acceptance,
            })
        })
        .collect()
}

fn run_both<S>(
    problem: &GraphColouring,
    selector: S,
    destroy: usize,
    iterations: u64,
    seed: u64,
) -> BothRoutes
where
    S: SelectFreed<GraphColouring> + SelectFreed<CspProblem<Colour>> + Copy,
{
    let order = problem.graph().order();

    let direct = colour()
        .problem(problem.clone())
        .initial(monochrome_start(order))
        .selector(selector)
        .destroy_vertices(destroy)
        .iterations(iterations)
        .seed(seed)
        .recorder(RecordingRecorder::default())
        .call();

    let declared = colour()
        .problem(problem.declared())
        .initial(monochrome_start(order))
        .selector(selector)
        .destroy_vertices(destroy)
        .iterations(iterations)
        .seed(seed)
        .recorder(RecordingRecorder::default())
        .call();

    BothRoutes {
        direct: trajectory(direct.recorder().events()),
        declared: trajectory(declared.recorder().events()),
        direct_rng: direct.rng.clone(),
        declared_rng: declared.rng.clone(),
        direct_best: direct.best.state().clone(),
        declared_best: declared.best.state().clone(),
    }
}

/// The law: the conflict-source route and the declared route take the
/// identical trajectory — same events in the same order, same draws, same
/// answer.
///
/// The RNG evidence is the strict half. Two searches can agree on every
/// score while consuming their streams differently, and that difference
/// would surface later as a divergence nobody could explain; comparing
/// the draw counts rules it out now.
#[test]
fn both_entry_points_take_the_identical_trajectory() {
    // A queen graph the search does not solve inside the budget, chosen
    // deliberately: an instance that solves in a handful of iterations
    // compares almost nothing, and this one keeps both routes walking for
    // the whole run.
    let problem = GraphColouring::new(queen(5), 5);
    let both = run_both(&problem, ConflictedK, 2, 800, 11);

    assert_eq!(
        both.direct, both.declared,
        "the two routes produced different event streams"
    );
    assert_eq!(both.direct_rng, both.declared_rng, "and different draws");
    assert_eq!(both.direct_best, both.declared_best);

    // Non-vacuity: an empty or trivial trajectory would satisfy the
    // equality without testing anything.
    assert_eq!(
        both.direct.len(),
        800,
        "the whole budget was walked, so the equality covers a real search"
    );
    assert!(
        both.direct
            .iter()
            .any(|event| event.outcome == AcceptanceOutcome::NewBest),
        "and the run made progress, or both routes merely failed identically"
    );
    assert!(
        both.direct
            .iter()
            .any(|event| event.outcome == AcceptanceOutcome::Rejected),
        "and rejected candidates, so the decision path was exercised too"
    );
}

/// The law: the routes agree across freeing rules and instance families,
/// not just on the one instance that was tried first.
///
/// Each case is a different shape of search — uniform freeing versus
/// conflict-directed, a structured instance versus a random one — and any
/// of them could expose a difference the others hide.
#[test]
fn the_routes_agree_across_freeing_rules_and_families() {
    let mut rng = DeterministicRng::new(4);
    let random = erdos_renyi(30, 30, &mut rng);

    let cases = [
        (
            // A run that SOLVES, so agreement is checked through success
            // as well as through the long stall above.
            "Grotzsch at its chromatic number",
            GraphColouring::new(mycielski_ladder(2), 4),
            Selection::Conflicted,
            2_usize,
        ),
        (
            "odd cycle, conflicted-k",
            GraphColouring::new(cycle(9), 3),
            Selection::Conflicted,
            1,
        ),
        (
            "odd cycle, random-k",
            GraphColouring::new(cycle(9), 3),
            Selection::Random,
            2,
        ),
        (
            "Grotzsch, random-k",
            GraphColouring::new(mycielski_ladder(2), 4),
            Selection::Random,
            3,
        ),
        (
            "random graph, conflicted-k",
            GraphColouring::new(random, 5),
            Selection::Conflicted,
            2,
        ),
    ];

    for (name, problem, freed, destroy) in cases {
        let both = run_both(&problem, freed, destroy, 1_500, 23);
        assert_eq!(both.direct, both.declared, "{name}: event streams differ");
        assert_eq!(both.direct_rng, both.declared_rng, "{name}: draws differ");
        assert!(
            !both.direct.is_empty(),
            "{name}: the case must actually run"
        );
    }
}

/// The static relationship route remains present when every edge is
/// satisfied: conflict-derived structure is empty in this state, while the
/// declared constraint route still names the same binary neighbours.
#[test]
fn satisfied_edges_have_identical_static_relationships() {
    let problem = GraphColouring::new(cycle(4), 2);
    let declared = problem.declared();
    let state = vec![0, 1, 0, 1];

    assert!(problem.evaluate(&state).conflicts().is_empty());
    let (declared_evaluation, _) = Problem::evaluate_with_work(
        &declared,
        &state,
        constraint_solver_lns::EvaluationContext::Transaction,
    );
    assert!(declared_evaluation.conflicts().is_empty());

    for vertex in 0..problem.graph().order() {
        let variable = VariableId(u32::try_from(vertex).expect("the fixture is small"));
        let mut direct = Vec::new();
        problem.related(variable, &mut direct);
        let mut declared_related = Vec::new();
        declared.related(variable, &mut declared_related);
        assert_eq!(direct, declared_related);
    }

    let mut neighbours = Vec::new();
    problem.related(VariableId(0), &mut neighbours);
    assert_eq!(
        neighbours,
        vec![(VariableId(1), 2), (VariableId(3), 2)],
        "a satisfied edge still contributes its static binary relationship"
    );

    let sentinel = (VariableId(99), 99);
    let mut appended = vec![sentinel];
    problem.related(VariableId(0), &mut appended);
    assert_eq!(appended[0], sentinel, "the caller's prefix is preserved");
    assert_eq!(&appended[1..], neighbours);

    let first_unknown =
        VariableId(u32::try_from(problem.graph().order()).expect("the fixture order fits u32"));
    for unknown in [first_unknown, VariableId(u32::MAX)] {
        let mut unchanged = vec![sentinel];
        problem.related(unknown, &mut unchanged);
        assert_eq!(unchanged, vec![sentinel]);
    }
}

/// The negative control: the comparison can fail.
///
/// Two genuinely different searches over the same instance — different
/// seeds — must produce different trajectories. Without this, the
/// equalities above would be equally green if the harness were comparing
/// a stream against itself.
#[test]
fn the_trajectory_comparison_can_distinguish_runs() {
    let problem = GraphColouring::new(mycielski_ladder(2), 4);
    let one = run_both(&problem, ConflictedK, 2, 2_000, 11);
    let other = run_both(&problem, ConflictedK, 2, 2_000, 12);

    assert_ne!(
        one.direct, other.direct,
        "different seeds must give different trajectories, or the \
         equality laws are comparing nothing"
    );
}
