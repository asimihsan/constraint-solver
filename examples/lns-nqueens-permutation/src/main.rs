// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Executable walkthrough: LNS on permutation boards versus first-choice hill
//! climbing, side by side on the same seeds.
//!
//! Each seed gets the same iteration budget in both searches. An LNS
//! iteration rearranges several queens where a hill-climbing iteration moves
//! one, so this is the motivation demonstration — not a cost-normalized
//! benchmark. Precision note: a hill-climbing run that ends with violations
//! proves only "not solved within budget"; first-choice sampling never
//! certifies that no improving single-queen move existed, so the summary
//! counts unsolved seeds, not certified local optima.

use std::error::Error;
use std::io::{self, Write as _};
use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_example_lns_nqueens_hill_climbing::{board_display, climb};
use constraint_solver_example_lns_nqueens_permutation::solve;
use constraint_solver_lns::{DestroySize, DeterministicRng, NoopRecorder};

const BOARD_SIDE: u8 = 16;
const SEEDS_TO_SCAN: u64 = 100;
const BUDGET_PER_SEED: u64 = 2_000;
const COLUMNS_TO_DESTROY: usize = 4;

fn main() -> Result<(), Box<dyn Error>> {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let budget = NonZeroU64::new(BUDGET_PER_SEED).ok_or("budget must be non-zero")?;
    let destroy = DestroySize::new(
        NonZeroUsize::new(COLUMNS_TO_DESTROY).ok_or("destroy size must be non-zero")?,
    );

    let mut climb_solved = 0_u64;
    let mut lns_solved = 0_u64;
    let mut lns_rescued = 0_u64;
    let mut example_solution: Option<(u64, Vec<u8>)> = None;

    for seed in 0..SEEDS_TO_SCAN {
        let rng = DeterministicRng::new(seed);
        let climb_report = climb(BOARD_SIDE, &rng, budget, NoopRecorder);
        let lns_report = solve(BOARD_SIDE, destroy, &rng, budget, NoopRecorder);

        let climb_feasible = climb_report.best.score().is_feasible();
        let lns_feasible = lns_report.best.score().is_feasible();
        climb_solved += u64::from(climb_feasible);
        lns_solved += u64::from(lns_feasible);
        lns_rescued += u64::from(lns_feasible && !climb_feasible);
        if lns_feasible && example_solution.is_none() {
            example_solution = Some((seed, lns_report.best.state().clone()));
        }

        writeln!(
            out,
            "seed {seed:>3}: hill-climb best = {:>2} ({} its) | lns best = {:>2} ({} its)",
            climb_report.best.score().violations().get(),
            climb_report.iterations,
            lns_report.best.score().violations().get(),
            lns_report.iterations,
        )?;
    }

    writeln!(
        out,
        "\n{BOARD_SIDE}-queens, {SEEDS_TO_SCAN} seeds, {BUDGET_PER_SEED} iterations each: \
         hill climbing solved {climb_solved}, \
         lns (destroy {COLUMNS_TO_DESTROY} columns) solved {lns_solved}, \
         including {lns_rescued} seeds hill climbing had not solved",
    )?;
    if let Some((seed, board)) = example_solution {
        writeln!(
            out,
            "example: seed {seed} board = {}",
            board_display(&board)
        )?;
    }
    Ok(())
}
