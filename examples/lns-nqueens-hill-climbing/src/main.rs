// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Executable walkthrough: first-choice hill climbing on n-queens, with the
//! board side set by `BOARD_SIDE`.
//!
//! Scans seeds until one solves within the per-seed budget, printing each
//! seed's terminal. Most seeds stall at a local optimum under greedy
//! acceptance — the documented behavior that motivates the larger
//! destroy/repair neighborhoods built on top of this kernel.

use std::error::Error;
use std::io::{self, Write as _};
use std::num::NonZeroU64;

use constraint_solver_example_lns_nqueens_hill_climbing::{NQueens, board_display, climb};
use constraint_solver_lns::{DeterministicRng, NoopRecorder, TerminalCause};

const BOARD_SIDE: u8 = 16;
const SEEDS_TO_SCAN: u64 = 100;
const BUDGET_PER_SEED: u64 = 2_000;

const fn cause_display(cause: &TerminalCause<NQueens>) -> &'static str {
    match cause {
        TerminalCause::BudgetExhausted => "budget-exhausted",
        TerminalCause::PhaseWorkExhausted { .. } => "phase-work-exhausted",
        TerminalCause::PhaseWorkAccountingRejected { .. } => "phase-work-accounting-rejected",
        TerminalCause::ContractViolation(_) => "contract-violation",
        TerminalCause::Abandoned { .. } => "abandoned",
        TerminalCause::FeasibilityReached { .. } => "feasibility-reached",
        // This walkthrough declares no stopping rule, so these endings are
        // unreachable here; rung 2's declared-layer n-queens adopts a
        // target of zero violations and ends in the first of them.
        TerminalCause::TargetReached { .. } => "target-reached",
        TerminalCause::Stagnated { .. } => "stagnated",
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let budget = NonZeroU64::new(BUDGET_PER_SEED).ok_or("budget must be non-zero")?;

    let mut solved = false;
    for seed in 0..SEEDS_TO_SCAN {
        let rng = DeterministicRng::new(seed);
        let report = climb(BOARD_SIDE, &rng, budget, NoopRecorder);
        let best = report.best.score();
        writeln!(
            out,
            "seed {seed:>3}: {} after {} iterations, best violations = {}",
            cause_display(&report.cause),
            report.iterations,
            best.violations().get(),
        )?;
        if best.is_feasible() {
            writeln!(
                out,
                "solved: seed {seed} board = {}",
                board_display(report.best.state()),
            )?;
            solved = true;
            break;
        }
    }
    if !solved {
        writeln!(
            out,
            "no seed in 0..{SEEDS_TO_SCAN} solved within {BUDGET_PER_SEED} iterations \
             (greedy hill climbing stalls at local optima; larger neighborhoods fix this)",
        )?;
    }
    Ok(())
}
