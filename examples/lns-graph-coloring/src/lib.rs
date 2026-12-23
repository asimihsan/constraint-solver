// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Fixed-`k` graph colouring, stated through the conflict-source entry.
//!
//! A colouring assigns one of `k` colours to every vertex; an edge whose
//! endpoints share a colour is a conflict. The problem is deliberately
//! written against [`MinConflictsProblem`] directly rather than through
//! the declared ⟨scope, test⟩ layer: it computes its own conflicts from
//! an adjacency structure and regenerates its own candidate menus, which
//! is the entry a caller with an existing domain model uses.
//!
//! Both routes are available and must agree — [`GraphColouring::declared`]
//! expresses the identical instance through the declared layer, and the
//! law suite pins that the two produce identical trajectories from
//! identical seeds. That agreement is what makes "use whichever entry
//! fits your domain" a claim rather than a hope.
//!
//! Instances are generated, not vendored: a Mycielski ladder (triangle-
//! free graphs whose chromatic number is known by construction), queen
//! graphs, and seeded Erdős–Rényi graphs. Generated instances keep the
//! fixture free of corpus licensing and make every law reproducible from
//! this file alone.

#![expect(
    clippy::expect_used,
    reason = "vertex counts are bounded by a graph the caller already built in \
              memory, so the u32 conversions cannot fail; threading a Result \
              through every accessor would obscure the contract without \
              removing an error case that exists"
)]

pub mod evidence;
pub mod instances;
mod portfolio_run;
mod problem;
mod repair;

pub use portfolio_run::{
    ColourPortfolioEngine, UniformPortfolioPolicy, colour_portfolio, portfolio_engine,
};

use std::collections::BTreeSet;

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_lns::{
    AcceptancePolicy, Conflict, ConflictEvaluation, ConflictSet, CspProblem,
    DeclaredEvaluationAllowance, DeclaredValidationAllowance, DestroyActionProblem,
    DestroySchedule, DestroySize, DeterministicRng, Engine, EventRecorder, FeasibilityFirstScore,
    IterationBudget, LnsProposer, MinConflictsProblem, MinConflictsRepair, NoQuality, Observers,
    PhaseWorkBudget, PhaseWorkBudgetComponents, RelatedVariables, Repair as _, RunSequence, Score,
    SelectFreed, StoppingRule, TerminalResult, VariableId, ViolationCount,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
/// A typed graph-colouring candidate-validation error.
pub enum GraphColouringValidationError {
    /// Candidate assignments disagree with the selected graph move.
    #[error("the generated graph-colouring candidate is invalid")]
    InvalidCandidate,
}

/// Problem-specific phase-budget construction for this executable comparison.
pub trait ColourRunProblem:
    MinConflictsProblem<Quality = NoQuality, Evaluation = ConflictEvaluation<NoQuality>>
    + DestroyActionProblem
{
    /// Builds allowances large enough for the requested fixed horizon.
    fn phase_work_budget(
        &self,
        iterations: u64,
        destroy_vertices: usize,
    ) -> PhaseWorkBudget<Self::Work>;
}

impl ColourRunProblem for GraphColouring {
    fn phase_work_budget(
        &self,
        iterations: u64,
        destroy_vertices: usize,
    ) -> PhaseWorkBudget<Self::Work> {
        let units = iterations
            .saturating_mul(u64::try_from(destroy_vertices).unwrap_or(u64::MAX).max(1))
            .saturating_mul(64)
            .saturating_add(iterations);
        let evaluations =
            iterations.saturating_mul(u64::try_from(self.graph.edges().len()).unwrap_or(u64::MAX));
        PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
            selection: constraint_solver_lns::CountedWork(units),
            realization: constraint_solver_lns::CountedWork(units),
            repair_construction: constraint_solver_lns::CountedWork(units),
            backend: constraint_solver_lns::CountedWork(units),
            materialization: constraint_solver_lns::CountedWork(units),
            evaluation: constraint_solver_lns::CountedWork(evaluations),
            validation: constraint_solver_lns::CountedWork(units),
        })
    }
}

impl<V> ColourRunProblem for CspProblem<V>
where
    V: Copy + Eq,
{
    fn phase_work_budget(
        &self,
        iterations: u64,
        destroy_vertices: usize,
    ) -> PhaseWorkBudget<Self::Work> {
        let units = iterations
            .saturating_mul(u64::try_from(destroy_vertices).unwrap_or(u64::MAX).max(1))
            .saturating_mul(64)
            .saturating_add(iterations);
        let inventory = constraint_solver_lns::Problem::inventory(self);
        let constraints = u64::try_from(inventory.constraint_scopes.len()).unwrap_or(u64::MAX);
        let decisions = u64::try_from(inventory.domains.len()).unwrap_or(u64::MAX);
        PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
            selection: constraint_solver_lns::CountedWork(units),
            realization: constraint_solver_lns::CountedWork(units),
            repair_construction: constraint_solver_lns::CountedWork(units),
            backend: constraint_solver_lns::CountedWork(units),
            materialization: constraint_solver_lns::CountedWork(units),
            evaluation: DeclaredEvaluationAllowance {
                evaluations: iterations,
                constraint_tests: iterations.saturating_mul(constraints),
                soft_objective_evaluations: iterations,
            },
            validation: DeclaredValidationAllowance {
                validations: iterations,
                decisions: iterations.saturating_mul(decisions),
                constraint_tests: iterations.saturating_mul(constraints),
                soft_objective_evaluations: iterations,
                evaluation_comparisons: iterations,
            },
        })
    }
}

/// A colour, dense from zero.
pub type Colour = u8;

/// An undirected simple graph over densely numbered vertices.
///
/// Edges are stored once per unordered pair (`left < right`) and also as
/// a per-vertex neighbour list, because the two consumers want different
/// shapes: conflict enumeration walks the edge list, and the incidence
/// probe walks one vertex's neighbours. Both are derived from the same
/// input at construction, so they cannot disagree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Graph {
    order: usize,
    edges: Vec<(usize, usize)>,
    neighbours: Vec<Vec<usize>>,
}

impl Graph {
    /// Builds a graph on `order` vertices from unordered pairs.
    ///
    /// Self-loops are rejected and duplicate pairs collapse: a colouring
    /// problem has no meaning for either, and silently keeping them would
    /// double-weight an edge in every conflict count.
    ///
    /// # Panics
    ///
    /// Panics on a self-loop, or an endpoint outside `0..order` — both
    /// are declaration errors in the caller's graph, not search states.
    #[must_use]
    pub fn new(order: usize, edges: impl IntoIterator<Item = (usize, usize)>) -> Self {
        let mut unique = BTreeSet::new();
        for (left, right) in edges {
            assert!(
                left < order && right < order,
                "an edge endpoint must name a vertex of the graph"
            );
            assert!(left != right, "a colouring graph has no self-loops");
            unique.insert(if left < right {
                (left, right)
            } else {
                (right, left)
            });
        }
        let deduplicated: Vec<(usize, usize)> = unique.into_iter().collect();
        let mut neighbours = vec![Vec::new(); order];
        for &(left, right) in &deduplicated {
            neighbours[left].push(right);
            neighbours[right].push(left);
        }
        Self {
            order,
            edges: deduplicated,
            neighbours,
        }
    }

    /// The number of vertices.
    #[must_use]
    pub const fn order(&self) -> usize {
        self.order
    }

    /// The unordered edges, each once, in ascending order.
    #[must_use]
    pub fn edges(&self) -> &[(usize, usize)] {
        &self.edges
    }

    /// The neighbours of one vertex, ascending.
    #[must_use]
    pub fn neighbours(&self, vertex: usize) -> &[usize] {
        &self.neighbours[vertex]
    }
}

/// Colouring `graph` with `colours` colours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphColouring {
    graph: Graph,
    colours: Colour,
    inventory: GraphColouringInventory,
}

/// Readable graph-colouring declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphColouringInventory {
    /// Undirected graph being coloured.
    pub graph: Graph,
    /// Available colours.
    pub colours: Colour,
}

/// Readable assignments made by one min-conflicts candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphColouringCandidate {
    /// Repaired vertices and their submitted colours.
    pub assignments: Vec<(VariableId, Colour)>,
}

impl GraphColouring {
    /// A fixed-`k` colouring problem.
    ///
    /// # Panics
    ///
    /// Panics when `colours` is zero: a vertex would have no legal value
    /// and every menu would be empty, which is a declaration error rather
    /// than a hard instance.
    #[must_use]
    pub fn new(graph: Graph, colours: Colour) -> Self {
        assert!(colours > 0, "a colouring needs at least one colour");
        let inventory = GraphColouringInventory {
            graph: graph.clone(),
            colours,
        };
        Self {
            graph,
            colours,
            inventory,
        }
    }

    /// The graph being coloured.
    #[must_use]
    pub const fn graph(&self) -> &Graph {
        &self.graph
    }

    /// How many colours the palette holds.
    #[must_use]
    pub const fn colours(&self) -> Colour {
        self.colours
    }

    /// The same instance expressed through the declared layer: one
    /// variable per vertex over the shared palette, and one pairwise
    /// constraint per edge demanding different colours.
    ///
    /// This exists to be compared against, not to be used — the law suite
    /// pins that a run through this declaration and a run through the
    /// direct implementation take identical trajectories. Two routes to
    /// one instance are only useful if they agree, and agreement is
    /// something to check rather than assume.
    #[must_use]
    pub fn declared(&self) -> CspProblem<Colour> {
        let mut problem = CspProblem::new();
        let palette: Vec<Colour> = (0..self.colours).collect();
        let order = u32::try_from(self.graph.order()).expect("vertex counts fit in u32");
        let vertices = problem.variables(order, palette);
        for &(left, right) in self.graph.edges() {
            problem.constraint(
                vec![vertices[left], vertices[right]],
                |ends| matches!(ends, [one, other] if one != other),
            );
        }
        problem
    }

    /// Evaluates a complete colouring into its conflict set.
    #[must_use]
    pub fn evaluate(&self, state: &[Colour]) -> ConflictEvaluation<NoQuality> {
        assert_eq!(
            state.len(),
            self.graph.order(),
            "a colouring assigns exactly one colour per vertex"
        );
        let conflicts: Vec<Conflict> = self
            .graph
            .edges()
            .iter()
            .filter(|(left, right)| state[*left] == state[*right])
            .map(|(left, right)| {
                let one = u32::try_from(*left).expect("vertex counts fit in u32");
                let other = u32::try_from(*right).expect("vertex counts fit in u32");
                Conflict::new(vec![VariableId(one), VariableId(other)])
            })
            .collect();
        let vocabulary = u32::try_from(self.graph.order()).expect("vertex counts fit in u32");
        ConflictEvaluation::new(ConflictSet::new(vocabulary, conflicts), NoQuality)
    }

    /// The vertices whose colour equals `colour`, for a caller rendering
    /// a colouring as classes rather than as an assignment.
    #[must_use]
    pub fn colour_class(state: &[Colour], colour: Colour) -> Vec<usize> {
        state
            .iter()
            .enumerate()
            .filter(|(_, assigned)| **assigned == colour)
            .map(|(vertex, _)| vertex)
            .collect()
    }
}

impl RelatedVariables for GraphColouring {
    /// Appends this vertex's static graph neighbours, each related by a
    /// binary edge constraint.
    ///
    /// The adjacency list is canonical (ascending, with duplicate edges
    /// removed by [`Graph::new`]), so this agrees with the declared route's
    /// one constraint per edge without consulting the current colouring.
    fn related(&self, variable: VariableId, out: &mut Vec<(VariableId, u32)>) {
        let Some(vertex) = variable.slot_within(self.graph.order()) else {
            return;
        };
        out.extend(self.graph.neighbours(vertex).iter().map(|neighbour| {
            (
                VariableId(u32::try_from(*neighbour).expect("vertex counts fit in u32")),
                2,
            )
        }));
    }
}

impl DestroyActionProblem for GraphColouring {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        action.destroy
    }
}

/// The score of a colouring, for a caller comparing two of them.
#[must_use]
pub fn colouring_score(problem: &GraphColouring, state: &[Colour]) -> Score<GraphColouring> {
    use constraint_solver_lns::Evaluation as _;
    problem.evaluate(state).score()
}

/// Runs any conflict-bearing problem through one fixed search
/// configuration.
///
/// Both entry points this crate exercises — the direct
/// [`MinConflictsProblem`] implementation and the declared expression of
/// the same instance — go through here, so a comparison between them
/// varies the problem and nothing else. Sharing the runner is what makes
/// "identical trajectories" a statement about the two routes rather than
/// about two configurations that happened to match.
///
/// The configuration is deliberately assembled through `Engine::builder`:
/// the common `constraint_solver_lns_config::solve_declared` facade accepts a
/// declared `CspProblem`, while this runner must accept both the direct
/// `MinConflictsProblem` implementation and its declared counterpart. A
/// fixture that could not state one shared advanced configuration could not
/// compare the two problem routes.
///
/// # Panics
///
/// Panics on a zero budget or destroy size, which are harness errors.
#[must_use]
#[bon::builder]
pub fn colour<P, S, Recorder>(
    /// The colouring problem to search; consumed by the run.
    problem: P,
    /// The colouring the run starts from.
    initial: P::State,
    /// Which vertices each destroy frees.
    selector: S,
    /// How many vertices each destroy frees.
    destroy_vertices: usize,
    /// The run's horizon, in whole iterations.
    iterations: u64,
    /// The run's seed; identical seeds replay identically.
    seed: u64,
    /// Engine-owned recorder recovered at terminal.
    recorder: Recorder,
) -> TerminalResult<ColourConfiguration, P, DestroySchedule, Recorder>
where
    P: ColourRunProblem,
    P::State: Clone,
    S: SelectFreed<P>,
    Recorder: EventRecorder<ColourConfiguration, P>,
{
    let destroy = DestroySize::new(
        NonZeroUsize::new(destroy_vertices).expect("a destroy frees at least one vertex"),
    );
    let budget = IterationBudget::iterations(
        NonZeroU64::new(iterations).expect("a run needs a nonzero budget"),
    );
    let solved = FeasibilityFirstScore::new(ViolationCount::new(0), NoQuality);
    let schedule = DestroySchedule::fixed(destroy);
    let repair = MinConflictsRepair::new(selector);
    let workspace = repair.new_workspace();
    let configuration = ColourConfiguration {
        destroy_vertices,
        iterations,
        seed,
    };
    let phase_work_budget = problem.phase_work_budget(iterations, destroy_vertices);
    Engine::builder()
        .started(RunSequence::new().start_run(configuration))
        .problem(problem)
        .proposer(LnsProposer::new(repair, workspace))
        .observers(Observers::new(schedule, recorder))
        .initial(initial)
        .budget(budget)
        .phase_work_budget(phase_work_budget)
        .rng(DeterministicRng::new(seed))
        .stopping(StoppingRule::none().with_target(solved))
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal()
}

/// Readable search configuration recorded at run start.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ColourConfiguration {
    /// Variables freed per candidate.
    pub destroy_vertices: usize,
    /// Whole run budget.
    pub iterations: u64,
    /// Deterministic seed.
    pub seed: u64,
}

/// The all-zero colouring: every vertex takes colour zero.
///
/// A deliberately terrible start — every edge is monochromatic — so a run
/// from here measures the search rather than the starting point.
#[must_use]
pub fn monochrome_start(order: usize) -> Vec<Colour> {
    vec![0; order]
}
