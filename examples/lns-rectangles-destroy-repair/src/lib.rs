// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Destroy/repair rectangle arrangement: quality-driven LNS on the layout
//! problem, and the first repair that can honestly fail.
//!
//! Hill climbing reaches feasible layouts easily on this problem — the stall
//! is quality: single-rectangle moves cannot relocate a connected cluster,
//! so connection distance plateaus. The repair here attacks exactly that:
//! free the scheduled number of random rectangles, then re-place each one
//! greedily at the conflict-free position nearest the centroid of its
//! already-placed connected partners. One move can pull a whole cluster
//! together.
//!
//! Two properties of this repair matter to the walkthrough:
//!
//! - **It can fail, honestly.** On a crowded grid a freed rectangle may
//!   have no conflict-free position; the repair passes, the engine charges
//!   the iteration, and the failure is visible in the event stream. This is
//!   the first walkthrough operator whose failure path is reachable with a
//!   real instance rather than a synthetic fixture.
//! - **It never worsens feasibility.** Kept rectangles are untouched and
//!   every freed rectangle is re-placed conflict-free against everything
//!   already placed, so the conflict count of a repaired layout never
//!   exceeds the current one (the law tests pin this monotonicity).
//!
//! The RNG chooses *which* rectangles to free; placement is a deterministic
//! greedy scan (nearest to partners, ties broken by scan order) that draws
//! nothing. The destroy selection's draw pattern depends on the rectangle
//! count and destroy size — never on the layout or on placement outcomes —
//! so per-seed replay is unaffected by whether repairs succeed or fail.
//! (The underlying bounded sampling may resample to stay unbiased, so the
//! exact word count is a property of the stream, not a fixed constant.)
//!
//! A failed re-placement is an executed, typed backend failure: the failure
//! belongs to this draw's freed set, so the engine charges its exact work,
//! emits a passed transaction, and a later draw gets its chance. On instances
//! with little free space the run keeps searching instead of dying on one
//! unlucky draw — and a permanently overcrowded instance burns its budget in
//! plain sight, one visible failure at a time.
//!
//! # The contrast pair
//!
//! Two repairs of different quality share the one [`solve_with`] entry:
//! [`RelocateTowardPartners`] (naive: a stuck placement is a pass) and
//! [`RelocateWithFallback`] (robust: a stuck placement reverts the whole
//! move to a charged no-op — it never passes). The pair's real lesson is provable, and the
//! authoring scans confirmed it 44/44: because both arms draw identically
//! and a rejected no-op costs the same charged iteration as a pass, the
//! robust arm is the naive arm with its failures *relabeled* — identical
//! trajectories, tied final scores on every seed, by construction. What
//! operator robustness buys is *observability*: a pass rate the event
//! stream exposes versus rejection noise, exactly the signal a future
//! adaptive layer consumes. The naive arm doubles as the deliberately
//! weak operator such a layer needs as a live control.

use std::num::NonZeroU64;

use constraint_solver_example_lns_rectangles_hill_climbing::{
    RectangleArrangement, Size, random_placement,
};
use constraint_solver_lns::{
    AcceptancePolicy, CountedWork, CountedWorkSpec, DestroySchedule, DestroySize, DeterministicRng,
    Engine, EventRecorder, IterationBudget, LnsProposer, Observers, PhaseWorkBudget,
    PhaseWorkBudgetComponents, RandomK, Repair, ReproducibleRng as _, RunSequence, StoppingRule,
    TerminalResult,
};

mod repair;

pub use repair::{RelocateTowardPartners, RelocateWithFallback, RelocateWorkspace};

/// The contrast pair's demonstration instance: three rectangles that
/// exactly tile a 10x2 strip, so re-placement often blocks and the naive
/// arm passes. Shared by the runner and the law tests.
#[must_use]
pub fn tight_instance() -> RectangleArrangement {
    RectangleArrangement::new(
        vec![
            Size {
                width: 4,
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
        ],
        vec![(0, 2)],
        Size {
            width: 10,
            height: 2,
        },
        0,
        (5, 1),
    )
}

/// Run-level deterministic allowances for rectangle relocation.
#[must_use]
pub fn relocation_phase_work_budget(
    problem: &RectangleArrangement,
    destroy: DestroySize,
    iterations: NonZeroU64,
) -> PhaseWorkBudget<CountedWorkSpec> {
    let transactions = iterations.get();
    let rectangles = u64::try_from(problem.sizes().len()).unwrap_or(u64::MAX);
    let repaired = u64::try_from(destroy.get())
        .unwrap_or(u64::MAX)
        .min(rectangles);
    let menu_shift = u32::try_from(rectangles).unwrap_or(u32::MAX);
    let menu_actions = 1_u64
        .checked_shl(menu_shift)
        .unwrap_or(u64::MAX)
        .saturating_sub(1);
    let grid_positions =
        u64::from(problem.grid().width).saturating_mul(u64::from(problem.grid().height));
    let pair_checks = (1..rectangles).sum::<u64>();
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(
            transactions.saturating_mul(rectangles.saturating_add(menu_actions).max(1)),
        ),
        realization: CountedWork(transactions.saturating_mul(repaired)),
        repair_construction: CountedWork(transactions.saturating_mul(repaired)),
        backend: CountedWork(
            transactions
                .saturating_mul(repaired)
                .saturating_mul(grid_positions),
        ),
        materialization: CountedWork(transactions.saturating_mul(repaired)),
        evaluation: CountedWork(transactions.saturating_mul(pair_checks.max(1))),
        validation: CountedWork(transactions),
    })
}

/// Runs LNS with the caller's choice of repair and a fixed degree of
/// destruction, returning the typed report.
///
/// Same composition contract as the hill-climbing walkthrough: the caller
/// owns the root stream, forks never consume parent state, and two child
/// streams (initial placement, search) make the start and the trajectory
/// independently reproducible. Both arms of the contrast pair run through
/// this one entry, so a comparison differs only in the repair.
#[must_use]
pub fn solve_with<R, Recorder>(
    repair: R,
    problem: RectangleArrangement,
    destroy: DestroySize,
    rng: &DeterministicRng,
    budget_iterations: NonZeroU64,
    recorder: Recorder,
) -> TerminalResult<RelocationConfiguration, RectangleArrangement, DestroySchedule, Recorder>
where
    R: Repair<RectangleArrangement>,
    Recorder: EventRecorder<RelocationConfiguration, RectangleArrangement>,
{
    let mut init_rng = rng.fork("initial-placement");
    let search_rng = rng.fork("search");
    let initial = random_placement(&problem, &mut init_rng);
    let phase_work_budget = relocation_phase_work_budget(&problem, destroy, budget_iterations);
    let workspace = repair.new_workspace();
    let proposer = LnsProposer::new(repair, workspace);
    let schedule = DestroySchedule::fixed(destroy);
    let configuration = RelocationConfiguration {
        destroy: destroy.get(),
        budget_iterations: budget_iterations.get(),
    };
    Engine::builder()
        .started(RunSequence::new().start_run(configuration))
        .problem(problem)
        .proposer(proposer)
        .observers(Observers::new(schedule, recorder))
        .initial(initial)
        .budget(IterationBudget::iterations(budget_iterations))
        .phase_work_budget(phase_work_budget)
        .rng(search_rng)
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal()
}

/// Runs LNS with the naive [`RelocateTowardPartners`] repair.
#[must_use]
pub fn solve<Recorder>(
    problem: RectangleArrangement,
    destroy: DestroySize,
    rng: &DeterministicRng,
    budget_iterations: NonZeroU64,
    recorder: Recorder,
) -> TerminalResult<RelocationConfiguration, RectangleArrangement, DestroySchedule, Recorder>
where
    Recorder: EventRecorder<RelocationConfiguration, RectangleArrangement>,
{
    solve_with(
        RelocateTowardPartners::new(RandomK),
        problem,
        destroy,
        rng,
        budget_iterations,
        recorder,
    )
}

/// Readable caller-owned relocation configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RelocationConfiguration {
    /// Rectangles freed per candidate.
    pub destroy: usize,
    /// Whole iteration budget.
    pub budget_iterations: u64,
}
