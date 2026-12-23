// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Executable walkthrough: rectangle layout under the library's
//! min-conflicts repair, with conflicts computed from geometry and
//! candidate menus regenerated from the current positions.
//!
//! Each seed scatters the rectangles, runs conflicted-k destroys with
//! min-conflicts repair, and reports the final score: gap violations
//! first (the hard half), then the bounding box's exact aspect distance
//! from the target ratio. The best layout across seeds is written out
//! as an SVG.

use std::error::Error;
use std::io::{self, Write as _};
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use constraint_solver_example_lns_rectangles_min_conflicts::{
    RectangleLayout, RectangleSearchRequest, search, svg,
};
use constraint_solver_lns::{
    ConflictedK, DeterministicRng, MinConflictsRepair, NoopRecorder, ProbeMeter,
    ReproducibleRng as _,
};

const SEEDS_TO_SCAN: u64 = 20;
const BUDGET_PER_SEED: u64 = 3_000;
const RECTANGLES_TO_DESTROY: usize = 2;

/// The best layout seen so far: violations, aspect distance, positions.
type BestLayout = (u32, i64, Vec<(i32, i32)>);

fn instance() -> RectangleLayout {
    RectangleLayout::builder()
        .sizes(vec![
            (18, 10),
            (12, 12),
            (10, 16),
            (14, 8),
            (8, 8),
            (16, 6),
            (6, 12),
            (10, 10),
        ])
        .gap(2)
        .target((16, 9))
        .build()
}

fn main() -> Result<(), Box<dyn Error>> {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let budget = NonZeroU64::new(BUDGET_PER_SEED).ok_or("budget must be non-zero")?;
    let destroy =
        NonZeroUsize::new(RECTANGLES_TO_DESTROY).ok_or("destroy size must be non-zero")?;
    let meter = ProbeMeter::new();

    let mut feasible = 0_u64;
    let mut best: Option<BestLayout> = None;
    for seed in 0..SEEDS_TO_SCAN {
        let layout = instance();
        let rng = DeterministicRng::new(seed);
        let start = layout.random_scatter(&mut rng.fork("scatter"));
        let report = search(RectangleSearchRequest {
            problem: layout,
            initial: start,
            repair: MinConflictsRepair::new(ConflictedK).metered(meter.clone()),
            destroy_rectangles: destroy,
            iterations: budget,
            rng: rng.fork("search"),
            recorder: NoopRecorder,
        });
        let score = report.best.score();
        let violations = score.violations().get();
        let aspect = score.quality().0;
        if violations == 0 {
            feasible += 1;
        }
        writeln!(
            out,
            "seed {seed:>2}: best violations = {violations}, aspect distance = {aspect}",
        )?;
        let better = match &best {
            None => true,
            Some((best_violations, best_aspect, _)) => {
                (violations, aspect) < (*best_violations, *best_aspect)
            }
        };
        if better {
            best = Some((violations, aspect, report.best.state().clone()));
        }
    }

    writeln!(
        out,
        "\n8 rectangles, {SEEDS_TO_SCAN} seeds, {BUDGET_PER_SEED} iterations, destroy \
         {RECTANGLES_TO_DESTROY} (conflicted): {feasible}/{SEEDS_TO_SCAN} seeds ended \
         feasible; {} candidate probes spent in total",
        meter.probes(),
    )?;
    writeln!(
        out,
        "\nthe probe count is tiny next to the iteration count because \
         conflicted-k has nothing to free once a layout is feasible: every \
         later iteration passes, and the aspect objective stops moving the \
         moment the gaps are satisfied. Quality progress under this \
         composition rides on conflict repair -- the recorded motivation for \
         quality-directed destroys, not a defect (the law suite pins the \
         stall).",
    )?;

    if let Some((violations, aspect, state)) = best {
        let layout = instance();
        let path = PathBuf::from("target/lns-rectangles-min-conflicts");
        std::fs::create_dir_all(&path)?;
        let file = path.join("best.svg");
        std::fs::write(&file, svg(&layout, &state))?;
        writeln!(
            out,
            "best layout ({violations} violations, aspect distance {aspect}) written to {}",
            file.display(),
        )?;
    }
    Ok(())
}
