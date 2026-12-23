// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Executable walkthrough: first-choice hill climbing on rectangle
//! arrangement, with a lexicographic soft objective.
//!
//! Scans seeds under a per-seed budget, printing each terminal's violation
//! count and quality pair. Feasible layouts are common here (single-rectangle
//! moves escape overlaps well); the interesting readout is the quality pair,
//! where connection distance strictly dominates aspect deviation — the two-phase
//! descent is visible in the printed pairs.

use std::error::Error;
use std::io::{self, Write as _};
use std::num::NonZeroU64;

use constraint_solver_example_lns_rectangles_hill_climbing::{Position, climb, demo_instance};
use constraint_solver_lns::{DeterministicRng, NoopRecorder};

const SEEDS_TO_SCAN: u64 = 20;
const BUDGET_PER_SEED: u64 = 4_000;

fn placement_display(placement: &[Position]) -> String {
    let cells: Vec<String> = placement
        .iter()
        .map(|pos| format!("({}, {})", pos.x, pos.y))
        .collect();
    format!("[{}]", cells.join(", "))
}

fn main() -> Result<(), Box<dyn Error>> {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let budget = NonZeroU64::new(BUDGET_PER_SEED).ok_or("budget must be non-zero")?;

    let mut best_feasible: Option<(u64, Vec<Position>)> = None;
    for seed in 0..SEEDS_TO_SCAN {
        let rng = DeterministicRng::new(seed);
        let report = climb(demo_instance(), &rng, budget, NoopRecorder);
        let score = report.best.score();
        let quality = score.quality();
        writeln!(
            out,
            "seed {seed:>3}: best violations = {:>2}, connection = {:>3}, aspect = {:>3}",
            score.violations().get(),
            quality.connection_distance,
            quality.aspect_deviation,
        )?;
        if score.is_feasible() && best_feasible.is_none() {
            best_feasible = Some((seed, report.best.state().clone()));
        }
    }
    if let Some((seed, placement)) = best_feasible {
        writeln!(
            out,
            "first feasible: seed {seed} placement = {}",
            placement_display(&placement),
        )?;
    } else {
        writeln!(
            out,
            "no seed in 0..{SEEDS_TO_SCAN} reached a feasible layout within \
             {BUDGET_PER_SEED} iterations",
        )?;
    }
    Ok(())
}
