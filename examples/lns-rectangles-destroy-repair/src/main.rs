// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Executable walkthrough: destroy/repair versus first-choice hill climbing
//! on rectangle arrangement, side by side on the same seeds.
//!
//! Both searches get the same iteration budget per seed. Feasibility is easy
//! for both; the comparison is the final *score* under the lexicographic
//! order (violations, then connection distance, then aspect deviation), and
//! the summary reports per-seed wins/ties/losses rather than an aggregate
//! mean, so no seed's result can mask another's.

use std::cmp::Ordering;
use std::error::Error;
use std::io::{self, Write};
use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_example_lns_rectangles_destroy_repair::{
    RelocateWithFallback, solve, solve_with, tight_instance,
};
use constraint_solver_example_lns_rectangles_hill_climbing::{climb, demo_instance};
use constraint_solver_lns::{
    DestroySize, DeterministicRng, LifecycleEvent, NoopRecorder, RandomK, RecordingRecorder,
    TransactionOutcome,
};

const SEEDS_TO_SCAN: u64 = 20;
const BUDGET_PER_SEED: u64 = 4_000;
const RECTANGLES_TO_DESTROY: usize = 2;

fn main() -> Result<(), Box<dyn Error>> {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let budget = NonZeroU64::new(BUDGET_PER_SEED).ok_or("budget must be non-zero")?;
    let destroy = DestroySize::new(
        NonZeroUsize::new(RECTANGLES_TO_DESTROY).ok_or("destroy size must be non-zero")?,
    );
    compare_with_hill_climbing(&mut out, budget, destroy)?;
    compare_contrast_pair(&mut out, budget, destroy)?;
    Ok(())
}

fn compare_with_hill_climbing(
    out: &mut impl Write,
    budget: NonZeroU64,
    destroy: DestroySize,
) -> Result<(), Box<dyn Error>> {
    let mut wins = 0_u64;
    let mut ties = 0_u64;
    let mut losses = 0_u64;
    for seed in 0..SEEDS_TO_SCAN {
        let rng = DeterministicRng::new(seed);
        let climb_report = climb(demo_instance(), &rng, budget, NoopRecorder);
        let lns_report = solve(demo_instance(), destroy, &rng, budget, NoopRecorder);

        let climb_score = climb_report.best.score();
        let lns_score = lns_report.best.score();
        let verdict = match lns_score.cmp(&climb_score) {
            Ordering::Less => {
                wins += 1;
                "lns"
            }
            Ordering::Equal => {
                ties += 1;
                "tie"
            }
            Ordering::Greater => {
                losses += 1;
                "climb"
            }
        };
        writeln!(
            out,
            "seed {seed:>3}: climb (v {}, conn {:>3}, aspect {:>3}) vs \
             lns (v {}, conn {:>3}, aspect {:>3}) -> {verdict}",
            climb_score.violations().get(),
            climb_score.quality().connection_distance,
            climb_score.quality().aspect_deviation,
            lns_score.violations().get(),
            lns_score.quality().connection_distance,
            lns_score.quality().aspect_deviation,
        )?;
    }
    writeln!(
        out,
        "\n{SEEDS_TO_SCAN} seeds, {BUDGET_PER_SEED} iterations each, destroy \
         {RECTANGLES_TO_DESTROY}: lns better on {wins}, tied on {ties}, worse on {losses} \
         (lexicographic: violations, connection distance, aspect deviation)",
    )?;
    Ok(())
}

fn compare_contrast_pair(
    out: &mut impl Write,
    budget: NonZeroU64,
    destroy: DestroySize,
) -> Result<(), Box<dyn Error>> {
    // The contrast pair on a tight instance: three rectangles exactly tile
    // a strip, so the naive arm's placements often block and pass. Both
    // arms draw identically, so trajectories match until the first stuck
    // placement — the readout is the pass count and where the score ends.
    writeln!(out, "\ncontrast pair on the tight 10x2 strip (destroy 2):")?;
    let mut fallback_wins = 0_u64;
    let mut pair_ties = 0_u64;
    let mut fallback_losses = 0_u64;
    for seed in 0..SEEDS_TO_SCAN {
        let rng = DeterministicRng::new(seed);
        let naive = solve(
            tight_instance(),
            destroy,
            &rng,
            budget,
            RecordingRecorder::default(),
        );
        let naive_passes = naive
            .recorder()
            .events()
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    LifecycleEvent::Transaction(transaction)
                        if matches!(transaction.outcome, TransactionOutcome::Passed(_))
                )
            })
            .count();
        let robust = solve_with(
            RelocateWithFallback::new(RandomK),
            tight_instance(),
            destroy,
            &rng,
            budget,
            NoopRecorder,
        );
        let verdict = match robust.best.score().cmp(&naive.best.score()) {
            Ordering::Less => {
                fallback_wins += 1;
                "fallback"
            }
            Ordering::Equal => {
                pair_ties += 1;
                "tie"
            }
            Ordering::Greater => {
                fallback_losses += 1;
                "naive"
            }
        };
        writeln!(
            out,
            "seed {seed:>3}: naive passes {naive_passes:>3}, \
             naive (v {}, conn {:>3}) vs fallback (v {}, conn {:>3}) -> {verdict}",
            naive.best.score().violations().get(),
            naive.best.score().quality().connection_distance,
            robust.best.score().violations().get(),
            robust.best.score().quality().connection_distance,
        )?;
    }
    writeln!(
        out,
        "contrast: fallback better on {fallback_wins}, tied on {pair_ties}, \
         worse on {fallback_losses}",
    )?;
    Ok(())
}
