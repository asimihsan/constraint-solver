// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Hill-climbing rectangle arrangement: the first walkthrough problem with a
//! real soft objective, and a library harness for quality-bearing search.
//!
//! Place rectangles on a grid so that none overlap (hard, with a minimum
//! gap), connected rectangles sit close together, and the layout's bounding
//! box approaches a target aspect ratio. Feasibility is the hard half of the
//! score; the two soft criteria form a **lexicographic** quality — connection
//! distance strictly dominates aspect deviation. The dominance hierarchy is
//! the field order of [`RectangleQuality`]: the derived `Ord` *is* the
//! declaration, so no amount of aspect improvement can buy one unit of
//! connection distance. This refusal to trade is deliberate: mixing incommensurable
//! criteria with weights demands a justified exchange rate, and there is
//! none. A search library never chooses that mix; the ordering lives in the
//! problem author's quality type, visible and testable.
//!
//! All arithmetic is exact integers: connection distance uses doubled-coordinate
//! centers (`2x + w`), and aspect deviation compares the bounding box to the
//! target ratio by cross-multiplication, so equality and ordering are never
//! subject to rounding.

use std::num::NonZeroU64;

use constraint_solver_lns::{
    AcceptancePolicy, DeterministicRng, Engine, EventRecorder, IterationBudget, NoPolicy,
    Observers, PhaseWorkBudget, PhaseWorkBudgetComponents, ReproducibleRng as _, RunSequence,
    StoppingRule, TerminalResult,
};

mod proposal;
mod search_contract;

pub use proposal::MoveOneRectangle;
pub use search_contract::{RectangleInventory, RectangleMoveAction, RectangleMoveCandidate};

/// A rectangle's dimensions, in grid cells.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Size {
    /// Width in cells.
    pub width: u32,
    /// Height in cells.
    pub height: u32,
}

/// A rectangle's top-left corner position on the grid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Position {
    /// Column of the top-left corner.
    pub x: u32,
    /// Row of the top-left corner.
    pub y: u32,
}

/// The two soft criteria, in dominance order.
///
/// The derived `Ord` compares fields lexicographically in declaration order,
/// so this struct *is* the preference declaration: connection distance strictly
/// dominates aspect deviation, and both are lower-is-better, matching the
/// quality contract. A layout that worsens connection distance by one cannot be
/// bought back by any aspect improvement.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RectangleQuality {
    /// Sum over connections of the Manhattan distance between rectangle
    /// centers, in doubled-coordinate units (centers computed as `2x + w`,
    /// so halves never round).
    pub connection_distance: u64,
    /// Cross-multiplied distance of the layout bounding box from the target
    /// aspect ratio: `|bounds_w * target_h - bounds_h * target_w|`. Zero
    /// exactly when the ratio is met.
    pub aspect_deviation: u64,
}

/// The rectangle-arrangement problem instance.
///
/// Contract on instances (nothing validates a caller-built one): at least
/// one rectangle; every size is non-zero on both axes and fits the grid;
/// connection endpoints index into the rectangle list. Contract on states,
/// documented on [`Problem::State`]: one in-bounds position per rectangle.
/// Violating the size contract is not detected: operators may silently
/// pass or place out of bounds rather than panic.
#[derive(Clone, Debug)]
pub struct RectangleArrangement {
    sizes: Vec<Size>,
    connections: Vec<(usize, usize)>,
    grid: Size,
    min_gap: u32,
    target_aspect: (u16, u16),
    inventory: RectangleInventory,
}

impl RectangleArrangement {
    /// An instance from its parts. `target_aspect` is a width:height ratio;
    /// `u16` components keep the cross-multiplied deviation inside `u64`
    /// with no overflow for any grid a `u32` can address.
    #[must_use]
    pub fn new(
        sizes: Vec<Size>,
        connections: Vec<(usize, usize)>,
        grid: Size,
        min_gap: u32,
        target_aspect: (u16, u16),
    ) -> Self {
        let inventory = RectangleInventory {
            sizes: sizes.clone(),
            connections: connections.clone(),
            grid,
            min_gap,
            target_aspect,
        };
        Self {
            sizes,
            connections,
            grid,
            min_gap,
            target_aspect,
            inventory,
        }
    }

    /// The rectangle sizes.
    #[must_use]
    pub fn sizes(&self) -> &[Size] {
        &self.sizes
    }

    /// The placement grid.
    #[must_use]
    pub const fn grid(&self) -> Size {
        self.grid
    }

    /// The minimum empty band required between rectangles.
    #[must_use]
    pub const fn min_gap(&self) -> u32 {
        self.min_gap
    }

    /// The connection graph, as index pairs into the rectangle list.
    #[must_use]
    pub fn connections(&self) -> &[(usize, usize)] {
        &self.connections
    }

    /// Computes the authoritative lexicographic score for a state.
    #[must_use]
    pub fn evaluate(
        &self,
        state: &[Position],
    ) -> constraint_solver_lns::FeasibilityFirstScore<RectangleQuality> {
        constraint_solver_lns::FeasibilityFirstScore::new(
            constraint_solver_lns::ViolationCount::new(conflicting_pairs(self, state)),
            RectangleQuality {
                connection_distance: connection_distance(self, state),
                aspect_deviation: aspect_deviation(self, state),
            },
        )
    }

    /// Builds exact seven-phase allowances for a fixed iteration horizon.
    pub fn phase_work_budget(
        &self,
        iterations: u64,
    ) -> PhaseWorkBudget<constraint_solver_lns::CountedWorkSpec> {
        let rectangles = u64::try_from(self.sizes.len()).unwrap_or(u64::MAX);
        let actions = (1..=rectangles).sum::<u64>();
        let pairs = (1..rectangles).sum::<u64>();
        PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
            selection: constraint_solver_lns::CountedWork(iterations.saturating_mul(actions)),
            realization: constraint_solver_lns::CountedWork(iterations),
            repair_construction: constraint_solver_lns::CountedWork(iterations),
            backend: constraint_solver_lns::CountedWork(iterations),
            materialization: constraint_solver_lns::CountedWork(iterations),
            evaluation: constraint_solver_lns::CountedWork(iterations.saturating_mul(pairs)),
            validation: constraint_solver_lns::CountedWork(iterations),
        })
    }
}

/// Whether two placed rectangles sit closer than the minimum gap (overlap
/// included).
///
/// Two rectangles satisfy the gap when a `min_gap`-wide empty band separates
/// them on at least one axis; with `min_gap = 0`, touching edges are legal.
#[must_use]
pub fn pair_conflicts(left: (Position, Size), right: (Position, Size), min_gap: u32) -> bool {
    let gap = u64::from(min_gap);
    let ((left_pos, left_size), (right_pos, right_size)) = (left, right);
    let separated_x = u64::from(left_pos.x) + u64::from(left_size.width) + gap
        <= u64::from(right_pos.x)
        || u64::from(right_pos.x) + u64::from(right_size.width) + gap <= u64::from(left_pos.x);
    let separated_y = u64::from(left_pos.y) + u64::from(left_size.height) + gap
        <= u64::from(right_pos.y)
        || u64::from(right_pos.y) + u64::from(right_size.height) + gap <= u64::from(left_pos.y);
    !(separated_x || separated_y)
}

/// Counts rectangle pairs closer than the minimum gap (overlap included).
#[must_use]
pub fn conflicting_pairs(problem: &RectangleArrangement, state: &[Position]) -> u32 {
    let mut pairs = 0_u32;
    for (left, (left_pos, left_size)) in state.iter().zip(&problem.sizes).enumerate() {
        for (right_pos, right_size) in state
            .iter()
            .zip(&problem.sizes)
            .skip(left.saturating_add(1))
        {
            if pair_conflicts(
                (*left_pos, *left_size),
                (*right_pos, *right_size),
                problem.min_gap,
            ) {
                pairs = pairs.saturating_add(1);
            }
        }
    }
    pairs
}

/// Sum over connections of the Manhattan distance between rectangle centers,
/// in doubled-coordinate units.
///
/// This is the first-order form of "closer in the diagram means closer on
/// the grid": each declared connection pulls its two rectangles together.
/// The global form — geometric distance should respect *graph* distance, so
/// two-hop neighbors sit farther than one-hop neighbors — is a distinct,
/// parameter-free ordinal criterion (count the pair-order inversions between
/// hop counts and Manhattan distances) and a candidate third component below
/// aspect deviation if an instance shows direct-connection length alone
/// producing tangled layouts.
#[must_use]
pub fn connection_distance(problem: &RectangleArrangement, state: &[Position]) -> u64 {
    problem
        .connections
        .iter()
        .map(|&(source, target)| {
            let (source_x, source_y) = doubled_center(state[source], problem.sizes[source]);
            let (target_x, target_y) = doubled_center(state[target], problem.sizes[target]);
            source_x.abs_diff(target_x) + source_y.abs_diff(target_y)
        })
        .sum()
}

/// A rectangle's center in doubled coordinates (`2x + w`, `2y + h`), so
/// halves never round.
#[must_use]
pub fn doubled_center(pos: Position, size: Size) -> (u64, u64) {
    (
        u64::from(pos.x) * 2 + u64::from(size.width),
        u64::from(pos.y) * 2 + u64::from(size.height),
    )
}

/// Cross-multiplied deviation of the layout bounding box from the target
/// aspect ratio. Zero exactly when `bounds_w : bounds_h` equals the target.
#[must_use]
pub fn aspect_deviation(problem: &RectangleArrangement, state: &[Position]) -> u64 {
    // One pass folds all four extrema; this runs once per engine iteration.
    // An empty state leaves the minima at MAX and the maxima at 0, and
    // saturating_sub keeps the degenerate bounding box at zero.
    let mut min_x = u64::MAX;
    let mut min_y = u64::MAX;
    let mut max_x = 0_u64;
    let mut max_y = 0_u64;
    for (pos, size) in state.iter().zip(&problem.sizes) {
        min_x = min_x.min(u64::from(pos.x));
        min_y = min_y.min(u64::from(pos.y));
        max_x = max_x.max(u64::from(pos.x) + u64::from(size.width));
        max_y = max_y.max(u64::from(pos.y) + u64::from(size.height));
    }
    let bounds_w = max_x.saturating_sub(min_x);
    let bounds_h = max_y.saturating_sub(min_y);
    let (target_w, target_h) = problem.target_aspect;
    (bounds_w * u64::from(target_h)).abs_diff(bounds_h * u64::from(target_w))
}

/// Moves one random rectangle to a random *different* in-bounds position.
///
/// When the *drawn* rectangle has exactly one legal position (it fills the
/// grid on both axes) the operator returns a charged pass — the failure
/// is a property of this draw, another rectangle may still have moves, and
/// the engine charges the iteration and continues. On an instance where
/// every rectangle is immovable the operator passes until the budget runs
/// out, visibly. Permanent exhaustion is claimed only for an instance
/// with no rectangles at all.
/// The walkthrough's demonstration instance: a hub with two chains.
///
/// Eight rectangles on a wide grid, a connection graph with one
/// high-degree hub, a one-cell minimum gap, and a 16:9 target aspect
/// ratio. Both seed-scan runners use it so their outputs compare like
/// for like.
#[must_use]
pub fn demo_instance() -> RectangleArrangement {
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

/// A uniformly random in-bounds placement drawn from the run's RNG.
#[must_use]
pub fn random_placement(
    problem: &RectangleArrangement,
    rng: &mut DeterministicRng,
) -> Vec<Position> {
    problem
        .sizes
        .iter()
        .map(|size| {
            let columns =
                usize::try_from(problem.grid.width.saturating_sub(size.width)).unwrap_or(0) + 1;
            let rows =
                usize::try_from(problem.grid.height.saturating_sub(size.height)).unwrap_or(0) + 1;
            Position {
                x: u32::try_from(rng.choose_index(columns).unwrap_or(0)).unwrap_or(0),
                y: u32::try_from(rng.choose_index(rows).unwrap_or(0)).unwrap_or(0),
            }
        })
        .collect()
}

/// Runs first-choice hill climbing and returns the typed report.
///
/// The caller owns the random stream: build one with
/// `DeterministicRng::new(seed)` for a standalone run, or pass a fork
/// of a larger program's root stream to compose this search into it. Forking
/// never consumes parent state, and two calls with the same parent stream
/// replay the identical run — fork a distinct child per attempt. Two child
/// streams are derived inside: one for the initial placement, one for the
/// search.
#[must_use]
pub fn climb<Recorder>(
    problem: RectangleArrangement,
    rng: &DeterministicRng,
    budget_iterations: NonZeroU64,
    recorder: Recorder,
) -> TerminalResult<RectangleRunConfiguration, RectangleArrangement, NoPolicy, Recorder>
where
    Recorder: EventRecorder<RectangleRunConfiguration, RectangleArrangement>,
{
    let mut init_rng = rng.fork("initial-placement");
    let search_rng = rng.fork("search");
    let initial = random_placement(&problem, &mut init_rng);
    let configuration = RectangleRunConfiguration {
        budget_iterations: budget_iterations.get(),
    };
    let phase_work_budget = problem.phase_work_budget(budget_iterations.get());
    Engine::builder()
        .started(RunSequence::new().start_run(configuration))
        .problem(problem)
        .proposer(MoveOneRectangle)
        .observers(Observers::new(NoPolicy, recorder))
        .initial(initial)
        .budget(IterationBudget::iterations(budget_iterations))
        .phase_work_budget(phase_work_budget)
        .rng(search_rng)
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal()
}

/// Readable caller-owned run configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RectangleRunConfiguration {
    /// Whole iteration budget.
    pub budget_iterations: u64,
}
