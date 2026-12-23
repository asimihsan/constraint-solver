// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Executable walkthrough: declared n-queens under the library's
//! min-conflicts search, greedy versus late acceptance side by side.
//!
//! The same instances and budgets the destroy/repair walkthrough scans
//! (16-queens, one hundred seeds, two thousand iterations), declared in
//! a dozen lines and solved by the library. Both arms share every seed,
//! start, and budget; the readout is per-seed and ends with win/tie/loss
//! counts, never a lone aggregate. The greedy arm's measured stall —
//! plateaus that sideways-rejecting acceptance cannot walk — is the
//! motivation; the late-acceptance arm shows the same declaration
//! solving once the acceptance policy admits sideways and worsening
//! moves, and its greedy-like share reports how often the fitness array
//! had degenerated to hill climbing anyway.
//!
//! A third comparison holds acceptance fixed and moves the destroy
//! schedule instead: a fixed size versus the reactive schedule that
//! grows the neighborhood on stalls and comes home on a new best,
//! closing with one pinned seed's size staircase and the measured
//! reason the reactive arm frees random columns rather than conflicted
//! ones.

use std::error::Error;
use std::io::{self, Write as _};
use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_example_lns_nqueens_declared::runner_config::{
    BOARD_SIDE, BUDGET_PER_SEED, COLUMNS_TO_DESTROY, LATE_ACCEPTANCE_HISTORY, REACTIVE_CEILING,
    REACTIVE_GROW_AFTER, SEEDS_TO_SCAN, STAIRCASE_SEED,
};
use constraint_solver_example_lns_nqueens_declared::{
    RecordedSolveRequest, reactive_schedule, solve_recorded, staircase,
};
use constraint_solver_lns::{
    AcceptanceOutcome, AcceptancePolicy, ConflictedK, CspProblem, DestroySchedule, DestroySize,
    DeterministicRng, LifecycleEvent, RandomK, RecordingRecorder, SelectFreed, TerminalCause,
    TerminalResult, TransactionOutcome,
};

type Report =
    TerminalResult<(), CspProblem<u8>, DestroySchedule, RecordingRecorder<(), CspProblem<u8>>>;

#[derive(Clone, Copy, Debug, Default)]
struct AcceptanceCounts {
    decided: u64,
    accepted_non_improving: u64,
}

impl std::ops::AddAssign for AcceptanceCounts {
    fn add_assign(&mut self, rhs: Self) {
        self.decided += rhs.decided;
        self.accepted_non_improving += rhs.accepted_non_improving;
    }
}

/// One arm's result on one seed.
enum SeedResult {
    Solved { iterations: u64 },
    Unsolved { best_violations: u64 },
}

impl SeedResult {
    /// Orders results for the per-seed comparison: solved beats unsolved,
    /// earlier solving beats later, fewer leftover violations beats more.
    const fn rank(&self) -> (u8, u64) {
        match self {
            Self::Solved { iterations } => (0, *iterations),
            Self::Unsolved { best_violations } => (1, *best_violations),
        }
    }
}

/// The one solve site: every arm of every scan runs this configuration.
fn run_seed_report<S>(
    seed: u64,
    budget: NonZeroU64,
    selector: S,
    schedule: DestroySchedule,
    policy: AcceptancePolicy,
) -> Report
where
    S: SelectFreed<CspProblem<u8>>,
{
    let rng = DeterministicRng::new(seed);
    solve_recorded(RecordedSolveRequest {
        n: BOARD_SIDE,
        selector,
        schedule,
        budget,
        rng: &rng,
        acceptance: policy,
        stagnation: None,
    })
}

fn run_seed<S>(
    seed: u64,
    budget: NonZeroU64,
    selector: S,
    schedule: DestroySchedule,
    policy: AcceptancePolicy,
) -> SeedResult
where
    S: SelectFreed<CspProblem<u8>>,
{
    let report = run_seed_report(seed, budget, selector, schedule, policy);
    seed_result(&report)
}

/// Runs one seed and recounts its acceptance behavior from the stream the
/// run itself recorded: the run-start record carries the initial score the
/// policy seeded from, so the counts need nothing but the observation
/// channel — and the recounter folds as the run goes, so the stream is
/// never retained.
fn run_seed_counted<S>(
    seed: u64,
    budget: NonZeroU64,
    selector: S,
    schedule: DestroySchedule,
    policy: &AcceptancePolicy,
) -> (SeedResult, AcceptanceCounts)
where
    S: SelectFreed<CspProblem<u8>>,
{
    let report = run_seed_report(seed, budget, selector, schedule, policy.clone());
    let mut counts = AcceptanceCounts::default();
    for event in report.recorder().events() {
        let LifecycleEvent::Transaction(transaction) = event else {
            continue;
        };
        if let TransactionOutcome::Decided(decision) = &transaction.outcome {
            counts.decided += 1;
            counts.accepted_non_improving +=
                u64::from(decision.acceptance == AcceptanceOutcome::AcceptedNonImproving);
        }
    }
    (seed_result(&report), counts)
}

/// Classifies a terminal report into the runner's per-seed vocabulary —
/// the one owning site for the solved/unsolved reading of a
/// [`TerminalCause`].
fn seed_result(report: &Report) -> SeedResult {
    match &report.cause {
        TerminalCause::FeasibilityReached { .. } | TerminalCause::TargetReached { .. } => {
            SeedResult::Solved {
                iterations: report.iterations,
            }
        }
        TerminalCause::BudgetExhausted
        | TerminalCause::Stagnated { .. }
        | TerminalCause::PhaseWorkExhausted { .. }
        | TerminalCause::PhaseWorkAccountingRejected { .. }
        | TerminalCause::Abandoned { .. }
        | TerminalCause::ContractViolation(_) => SeedResult::Unsolved {
            best_violations: u64::from(report.best.score().violations().get()),
        },
    }
}

/// How many of a scan's per-seed results solved.
fn solved_count(results: &[SeedResult]) -> usize {
    results
        .iter()
        .filter(|result| matches!(result, SeedResult::Solved { .. }))
        .count()
}

fn describe(result: &SeedResult) -> String {
    match result {
        SeedResult::Solved { iterations } => format!("solved@{iterations:>4}"),
        SeedResult::Unsolved { best_violations } => format!("unsolved(v={best_violations})"),
    }
}

fn median_solving_iteration(results: &[SeedResult]) -> u64 {
    let mut iterations: Vec<u64> = results
        .iter()
        .filter_map(|result| match result {
            SeedResult::Solved { iterations } => Some(*iterations),
            SeedResult::Unsolved { .. } => None,
        })
        .collect();
    iterations.sort_unstable();
    iterations
        .get(usize::midpoint(0, iterations.len()))
        .copied()
        .unwrap_or(0)
}

fn main() -> Result<(), Box<dyn Error>> {
    let stdout = io::stdout();
    let mut out = stdout.lock();

    let mut greedy_counts = AcceptanceCounts::default();
    let mut late_counts = AcceptanceCounts::default();
    let budget = NonZeroU64::new(BUDGET_PER_SEED).ok_or("budget must be non-zero")?;
    let destroy = DestroySize::new(
        NonZeroUsize::new(COLUMNS_TO_DESTROY).ok_or("destroy size must be non-zero")?,
    );
    let history =
        NonZeroUsize::new(LATE_ACCEPTANCE_HISTORY).ok_or("history length must be non-zero")?;

    let mut greedy_results = Vec::new();
    let mut late_results = Vec::new();
    let (mut wins, mut ties, mut losses) = (0_u64, 0_u64, 0_u64);
    for seed in 0..SEEDS_TO_SCAN {
        let (greedy, seed_greedy_counts) = run_seed_counted(
            seed,
            budget,
            ConflictedK,
            DestroySchedule::fixed(destroy),
            &AcceptancePolicy::greedy(),
        );
        greedy_counts += seed_greedy_counts;
        let (late, seed_late_counts) = run_seed_counted(
            seed,
            budget,
            ConflictedK,
            DestroySchedule::fixed(destroy),
            &AcceptancePolicy::late_acceptance(history),
        );
        late_counts += seed_late_counts;
        match late.rank().cmp(&greedy.rank()) {
            std::cmp::Ordering::Less => wins += 1,
            std::cmp::Ordering::Equal => ties += 1,
            std::cmp::Ordering::Greater => losses += 1,
        }
        writeln!(
            out,
            "seed {seed:>3}: greedy {:<16} late-acceptance {}",
            describe(&greedy),
            describe(&late),
        )?;
        greedy_results.push(greedy);
        late_results.push(late);
    }

    writeln!(
        out,
        "\n{BOARD_SIDE}-queens, {SEEDS_TO_SCAN} seeds, {BUDGET_PER_SEED} iterations, \
         destroy {COLUMNS_TO_DESTROY} (conflicted), shared seeds and starts:\n\
         greedy          solved {:>3}/{SEEDS_TO_SCAN}, median solving iteration {}\n\
         late-acceptance solved {:>3}/{SEEDS_TO_SCAN}, median solving iteration {} \
         (history {LATE_ACCEPTANCE_HISTORY})\n\
         per-seed (late-acceptance vs greedy): {wins} wins / {ties} ties / {losses} losses",
        solved_count(&greedy_results),
        median_solving_iteration(&greedy_results),
        solved_count(&late_results),
        median_solving_iteration(&late_results),
    )?;
    writeln!(
        out,
        "\nacceptance telemetry: the late-acceptance arm decided {} iterations and \
         accepted {} non-improving candidates. The greedy arm accepted {} \
         non-improving candidates across {} decisions.",
        late_counts.decided,
        late_counts.accepted_non_improving,
        greedy_counts.accepted_non_improving,
        greedy_counts.decided,
    )?;
    writeln!(
        out,
        "\nthe measured landscape: greedy acceptance rejects sideways (equal-violation) \
         reassignments and stalls on plateaus textbook min-conflicts walks freely; \
         late acceptance admits sideways moves and candidates beating a \
         {LATE_ACCEPTANCE_HISTORY}-iteration-old score, and the same declaration \
         solves. The greedy arm's stall is the recorded motivation for the \
         acceptance seam, kept visible here rather than tuned away.",
    )?;

    destroy_schedule_arm(&mut out, budget, destroy)?;
    Ok(())
}

/// The destroy-schedule comparison: greedy acceptance throughout, fixed
/// destroy size versus the reactive schedule that grows on stalls and
/// resets on a new best. Random-k freeing, because conflicted-k clamps
/// the freed set to the conflicted pool and a near-miss plateau has too
/// few conflicted columns for a grown size to mean anything — the
/// clamped scan is reported at the end so the limitation stays visible.
fn destroy_schedule_arm(
    out: &mut impl io::Write,
    budget: NonZeroU64,
    destroy: DestroySize,
) -> Result<(), Box<dyn Error>> {
    writeln!(
        out,
        "\n--- destroy schedules under greedy acceptance (random-k freeing) ---\n",
    )?;
    let mut fixed_results = Vec::new();
    let mut reactive_results = Vec::new();
    let (mut wins, mut ties, mut losses) = (0_u64, 0_u64, 0_u64);
    for seed in 0..SEEDS_TO_SCAN {
        let fixed = run_seed(
            seed,
            budget,
            RandomK,
            DestroySchedule::fixed(destroy),
            AcceptancePolicy::greedy(),
        );
        let reactive = run_seed(
            seed,
            budget,
            RandomK,
            reactive_schedule(),
            AcceptancePolicy::greedy(),
        );
        match reactive.rank().cmp(&fixed.rank()) {
            std::cmp::Ordering::Less => wins += 1,
            std::cmp::Ordering::Equal => ties += 1,
            std::cmp::Ordering::Greater => losses += 1,
        }
        writeln!(
            out,
            "seed {seed:>3}: fixed {:<16} reactive {}",
            describe(&fixed),
            describe(&reactive),
        )?;
        fixed_results.push(fixed);
        reactive_results.push(reactive);
    }

    writeln!(
        out,
        "\nfixed({COLUMNS_TO_DESTROY})                          solved {:>3}/{SEEDS_TO_SCAN}, \
         median solving iteration {}\n\
         reactive({COLUMNS_TO_DESTROY}->{REACTIVE_CEILING}, grow after {REACTIVE_GROW_AFTER}) \
         solved {:>3}/{SEEDS_TO_SCAN}, median solving iteration {}\n\
         per-seed (reactive vs fixed): {wins} wins / {ties} ties / {losses} losses",
        solved_count(&fixed_results),
        median_solving_iteration(&fixed_results),
        solved_count(&reactive_results),
        median_solving_iteration(&reactive_results),
    )?;

    narrate_staircase(out, budget)?;

    let clamped_solved = (0..SEEDS_TO_SCAN)
        .filter(|&seed| {
            matches!(
                run_seed(
                    seed,
                    budget,
                    ConflictedK,
                    reactive_schedule(),
                    AcceptancePolicy::greedy(),
                ),
                SeedResult::Solved { .. }
            )
        })
        .count();
    writeln!(
        out,
        "\nthe clamp, measured: the same reactive schedule under conflicted-k freeing \
         solves {clamped_solved}/{SEEDS_TO_SCAN} — no better than fixed({COLUMNS_TO_DESTROY}), \
         because conflicted-k frees at most the currently conflicted columns and a \
         near-miss plateau has too few of them for a grown size to change the move. \
         Growing the neighborhood only helps when the freeing rule can actually use \
         the extra room.",
    )?;
    Ok(())
}

/// Replays and prints the pinned seed's destroy-size staircase: the
/// event stream fed through a fresh copy of the run's schedule, exactly
/// the feed the engine gave the live one.
fn narrate_staircase(out: &mut impl io::Write, budget: NonZeroU64) -> Result<(), Box<dyn Error>> {
    let rng = DeterministicRng::new(STAIRCASE_SEED);
    let report = solve_recorded(RecordedSolveRequest {
        n: BOARD_SIDE,
        selector: RandomK,
        schedule: reactive_schedule(),
        budget,
        rng: &rng,
        acceptance: AcceptancePolicy::greedy(),
        stagnation: None,
    });
    let steps = staircase(reactive_schedule(), report.recorder().events());
    let rendered: Vec<String> = steps
        .iter()
        .map(|(size, iterations)| format!("{size}x{iterations}"))
        .collect();
    writeln!(
        out,
        "\nthe staircase, seed {STAIRCASE_SEED} (size x iterations held): {} -> {} \
         — every {REACTIVE_GROW_AFTER}-iteration stall grows the neighborhood by one \
         column until the plateau breaks; a new best would have sent it home to \
         {COLUMNS_TO_DESTROY}. Fixed({COLUMNS_TO_DESTROY}) leaves this seed unsolved.",
        rendered.join(" "),
        match seed_result(&report) {
            SeedResult::Solved { iterations } => format!("solved@{iterations}"),
            SeedResult::Unsolved { .. } => "unsolved".to_owned(),
        },
    )?;
    Ok(())
}
