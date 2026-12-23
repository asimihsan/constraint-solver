// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Rectangle layout with conflicts *computed* from geometry — no
//! declared constraints — and each rectangle's candidate menu
//! regenerated from the other rectangles' current positions.
//!
//! The problem: place different-sized rectangles so that no two come
//! closer than a minimum gap (hard), while the layout's bounding box
//! approaches a target aspect ratio (soft). The hard half enters the
//! search as a conflict set — one conflict per overlapping pair, built
//! by scanning the current geometry — so the library's min-conflicts
//! repair applies unchanged: the same
//! [`constraint_solver_lns::MinConflictsProblem`] contract the
//! declared layer satisfies with static domains is satisfied here with
//! menus derived from live positions (slots beside each other
//! rectangle's current edges).
//!
//! All arithmetic is exact: positions and sizes are integers, and
//! aspect deviation compares the bounding box to the target ratio by
//! cross-multiplication, so equality and ordering are never at the
//! mercy of floating-point rounding.

mod problem;
mod repair;

use std::fmt::Write as _;
use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_lns::{
    AcceptancePolicy, Conflict, ConflictEvaluation, ConflictSet, DestroyActionProblem,
    DestroySchedule, DestroySize, DeterministicRng, Engine, EventRecorder, IterationBudget,
    LnsProposer, MinConflictsRepair, Observers, PhaseWorkBudget, PhaseWorkBudgetComponents,
    Repair as _, ReproducibleRng as _, RunSequence, SelectFreed, StoppingRule, TerminalResult,
    VariableId,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
/// A typed graph-colouring candidate-validation error.
pub enum RectangleValidationError {
    /// Candidate assignments disagree with the selected rectangle move.
    #[error("the generated rectangle candidate is invalid")]
    InvalidCandidate,
}

/// A rectangle's top-left position on the integer plane.
pub type Position = (i32, i32);

/// Soft quality: the layout's exact aspect deviation.
///
/// How far the bounding box is from the target aspect ratio, by
/// cross-multiplication — `|width * target_height - height * target_width|`
/// — so a perfect match is exactly zero and ordering is exact. Lower is
/// better, and feasibility strictly dominates it in the score.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct AspectDistance(pub i64);

/// The layout instance: rectangle sizes, the minimum gap, and the
/// target aspect ratio. States assign one [`Position`] per rectangle,
/// in declaration order.
pub struct RectangleLayout {
    sizes: Vec<(i32, i32)>,
    gap: i32,
    target: (i32, i32),
    inventory: RectangleInventory,
}

/// Readable immutable rectangle declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RectangleInventory {
    /// Rectangle dimensions in variable order.
    pub sizes: Vec<(i32, i32)>,
    /// Required visible gap.
    pub gap: i32,
    /// Target bounding-box ratio.
    pub target: (i32, i32),
}

/// Readable assignments made by one min-conflicts candidate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RectangleCandidate {
    /// Repaired rectangles and their submitted positions.
    pub assignments: Vec<(VariableId, Position)>,
}

#[bon::bon]
impl RectangleLayout {
    /// An instance over `sizes` (width, height — all positive), a
    /// minimum `gap`, and a `target` aspect ratio (width : height).
    ///
    /// # Panics
    ///
    /// Panics on an empty instance, a non-positive dimension, gap, or
    /// target component — a degenerate instance is a declaration error,
    /// not a search state.
    #[must_use]
    #[builder]
    pub fn new(
        /// Rectangle (width, height) pairs, one per variable, in
        /// declaration order. All positive.
        sizes: Vec<(i32, i32)>,
        /// The minimum visible gap between any two rectangles.
        gap: i32,
        /// The target aspect ratio of the bounding box (width : height).
        target: (i32, i32),
    ) -> Self {
        assert!(
            !sizes.is_empty(),
            "an instance needs at least one rectangle"
        );
        assert!(
            sizes
                .iter()
                .all(|(width, height)| *width > 0_i32 && *height > 0_i32),
            "rectangle dimensions must be positive"
        );
        assert!(gap > 0_i32, "the minimum gap must be positive");
        assert!(
            target.0 > 0_i32 && target.1 > 0_i32,
            "the target aspect ratio must be positive"
        );
        let inventory = RectangleInventory {
            sizes: sizes.clone(),
            gap,
            target,
        };
        Self {
            sizes,
            gap,
            target,
            inventory,
        }
    }

    /// The declared sizes, in variable order.
    #[must_use]
    pub fn sizes(&self) -> &[(i32, i32)] {
        &self.sizes
    }

    /// The required visible gap.
    #[must_use]
    pub const fn gap(&self) -> i32 {
        self.gap
    }

    /// Evaluates a complete layout into computed conflicts and exact quality.
    #[must_use]
    pub fn evaluate(&self, state: &[Position]) -> ConflictEvaluation<AspectDistance> {
        assert_eq!(
            state.len(),
            self.sizes.len(),
            "a state must place every declared rectangle exactly once"
        );
        let mut conflicts = Vec::new();
        for first in 0..state.len() {
            for second in first.saturating_add(1)..state.len() {
                if self.too_close(state, first, second) {
                    conflicts.push(Conflict::new(vec![
                        VariableId(u32::try_from(first).unwrap_or(u32::MAX)),
                        VariableId(u32::try_from(second).unwrap_or(u32::MAX)),
                    ]));
                }
            }
        }
        ConflictEvaluation::new(
            ConflictSet::new(
                u32::try_from(self.sizes.len()).unwrap_or(u32::MAX),
                conflicts,
            ),
            self.aspect_distance(state),
        )
    }

    fn phase_work_budget(
        &self,
        iterations: u64,
        destroy_rectangles: usize,
    ) -> PhaseWorkBudget<constraint_solver_lns::CountedWorkSpec> {
        let units = iterations
            .saturating_mul(u64::try_from(destroy_rectangles).unwrap_or(u64::MAX).max(1))
            .saturating_mul(64)
            .saturating_add(iterations);
        let pairs = u64::try_from((1..self.sizes.len()).sum::<usize>()).unwrap_or(u64::MAX);
        PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
            selection: constraint_solver_lns::CountedWork(
                iterations.saturating_mul(u64::try_from(self.sizes.len()).unwrap_or(u64::MAX)),
            ),
            realization: constraint_solver_lns::CountedWork(units),
            repair_construction: constraint_solver_lns::CountedWork(units),
            backend: constraint_solver_lns::CountedWork(units),
            materialization: constraint_solver_lns::CountedWork(units),
            evaluation: constraint_solver_lns::CountedWork(iterations.saturating_mul(pairs)),
            validation: constraint_solver_lns::CountedWork(iterations),
        })
    }

    /// Whether rectangles `first` and `second` (by slot) violate the gap
    /// on `state`: their boxes, kept `gap` apart per axis, intersect.
    #[must_use]
    pub fn too_close(&self, state: &[Position], first: usize, second: usize) -> bool {
        let (first_x, first_y) = (i64::from(state[first].0), i64::from(state[first].1));
        let (second_x, second_y) = (i64::from(state[second].0), i64::from(state[second].1));
        let (first_width, first_height) = (
            i64::from(self.sizes[first].0),
            i64::from(self.sizes[first].1),
        );
        let (second_width, second_height) = (
            i64::from(self.sizes[second].0),
            i64::from(self.sizes[second].1),
        );
        let gap = i64::from(self.gap);
        first_x < second_x + second_width + gap
            && second_x < first_x + first_width + gap
            && first_y < second_y + second_height + gap
            && second_y < first_y + first_height + gap
    }

    /// The bounding box of the layout as `(width, height)`.
    #[must_use]
    pub fn bounding_box(&self, state: &[Position]) -> (i64, i64) {
        let mut min_x = i64::MAX;
        let mut min_y = i64::MAX;
        let mut max_x = i64::MIN;
        let mut max_y = i64::MIN;
        for (slot, (x, y)) in state.iter().enumerate() {
            let (width, height) = self.sizes[slot];
            min_x = min_x.min(i64::from(*x));
            min_y = min_y.min(i64::from(*y));
            max_x = max_x.max(i64::from(*x) + i64::from(width));
            max_y = max_y.max(i64::from(*y) + i64::from(height));
        }
        (max_x - min_x, max_y - min_y)
    }

    /// The soft objective on `state`: bounding-box aspect distance from
    /// the target, by cross-multiplication.
    #[must_use]
    pub fn aspect_distance(&self, state: &[Position]) -> AspectDistance {
        let (width, height) = self.bounding_box(state);
        AspectDistance((width * i64::from(self.target.1) - height * i64::from(self.target.0)).abs())
    }

    /// A deterministic scattered start: each rectangle drawn uniformly
    /// over a square whose side is the sum of all widths, so starts are
    /// crowded enough to conflict but never degenerate.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "the span is positive by construction, so a draw always lands"
    )]
    pub fn random_scatter(&self, rng: &mut DeterministicRng) -> Vec<Position> {
        let width_sum: i64 = self.sizes.iter().map(|(width, _)| i64::from(*width)).sum();
        let span = usize::try_from(width_sum).expect("positive widths sum to a positive span");
        self.sizes
            .iter()
            .map(|_| {
                let x = rng.choose_index(span).expect("span is non-zero");
                let y = rng.choose_index(span).expect("span is non-zero");
                (
                    i32::try_from(x).expect("span fits i32"),
                    i32::try_from(y).expect("span fits i32"),
                )
            })
            .collect()
    }
}

impl DestroyActionProblem for RectangleLayout {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        action.destroy
    }
}

/// Readable caller-owned run configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RectangleSearchConfiguration {
    /// Maximum rectangles repaired per iteration.
    pub destroy_rectangles: usize,
    /// Whole iteration budget.
    pub iterations: u64,
}

/// Runs min-conflicts repair with an engine-owned schedule and recorder.
pub struct RectangleSearchRequest<S, Recorder> {
    /// Problem inventory and geometric objective authority.
    pub problem: RectangleLayout,
    /// Caller-selected initial rectangle positions.
    pub initial: Vec<Position>,
    /// Selector-configured min-conflicts repair.
    pub repair: MinConflictsRepair<S>,
    /// Fixed destroy size for the run.
    pub destroy_rectangles: NonZeroUsize,
    /// Whole-iteration run budget.
    pub iterations: NonZeroU64,
    /// Reproducible search stream.
    pub rng: DeterministicRng,
    /// Engine-owned event recorder recovered at terminal.
    pub recorder: Recorder,
}

/// Runs min-conflicts repair with an engine-owned schedule and recorder.
#[must_use]
pub fn search<S, Recorder>(
    request: RectangleSearchRequest<S, Recorder>,
) -> TerminalResult<RectangleSearchConfiguration, RectangleLayout, DestroySchedule, Recorder>
where
    S: SelectFreed<RectangleLayout>,
    Recorder: EventRecorder<RectangleSearchConfiguration, RectangleLayout>,
{
    let RectangleSearchRequest {
        problem,
        initial,
        repair,
        destroy_rectangles,
        iterations,
        rng,
        recorder,
    } = request;
    let destroy = DestroySize::new(destroy_rectangles);
    let schedule = DestroySchedule::fixed(destroy);
    let workspace = repair.new_workspace();
    let configuration = RectangleSearchConfiguration {
        destroy_rectangles: destroy_rectangles.get(),
        iterations: iterations.get(),
    };
    let phase_work_budget = problem.phase_work_budget(iterations.get(), destroy_rectangles.get());
    Engine::builder()
        .started(RunSequence::new().start_run(configuration))
        .problem(problem)
        .proposer(LnsProposer::new(repair, workspace))
        .observers(Observers::new(schedule, recorder))
        .initial(initial)
        .budget(IterationBudget::iterations(iterations))
        .phase_work_budget(phase_work_budget)
        .rng(rng)
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal()
}

const SVG_MARGIN: i64 = 4;
const SVG_FILLS: [&str; 4] = ["#4e79a7", "#f28e2b", "#59a14f", "#e15759"];

/// Renders a layout as a standalone SVG document: one `<rect>` per
/// rectangle over the layout's bounding box, with a small margin.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "writing into a String cannot fail; the expect is unreachable"
)]
pub fn svg(layout: &RectangleLayout, state: &[Position]) -> String {
    let min_x = state
        .iter()
        .map(|(x, _)| i64::from(*x))
        .min()
        .unwrap_or(0_i64)
        - SVG_MARGIN;
    let min_y = state
        .iter()
        .map(|(_, y)| i64::from(*y))
        .min()
        .unwrap_or(0_i64)
        - SVG_MARGIN;
    let (width, height) = layout.bounding_box(state);
    let mut out = String::new();
    writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{min_x} {min_y} {} {}\">",
        width + 2_i64 * SVG_MARGIN,
        height + 2_i64 * SVG_MARGIN,
    )
    .expect("String writes are infallible");
    let mut fills = SVG_FILLS.iter().cycle();
    for (slot, (x, y)) in state.iter().enumerate() {
        let (rect_width, rect_height) = layout.sizes()[slot];
        let fill = fills.next().unwrap_or(&SVG_FILLS[0]);
        writeln!(
            out,
            "  <rect x=\"{x}\" y=\"{y}\" width=\"{rect_width}\" height=\"{rect_height}\" \
             fill=\"{fill}\" stroke=\"#333\"/>",
        )
        .expect("String writes are infallible");
    }
    out.push_str("</svg>\n");
    out
}
