// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shared readable projection of the complete reconnaissance evidence.

use std::fmt::Write as _;

use super::{ReconnaissanceReport, WorkVector};

/// Renders every retained trial plus the mechanics disposition.
#[must_use]
#[expect(
    clippy::let_underscore_must_use,
    reason = "formatting into an owned String is infallible; the bindings avoid transient allocations"
)]
pub fn render_markdown(report: &ReconnaissanceReport) -> String {
    let mut output = format!(
        "# Destroy-set mechanics reconnaissance\n\n\
         - Protocol: `{}`\n\
         - Disposition: `{}`\n\
         - Complete rows: `{}`\n\n\
         ## Frozen selected sets\n\n",
        report.protocol_version, report.disposition, report.expected_rows,
    );
    for selected in &report.selected_sets {
        let _ = writeln!(
            output,
            "- `{}`: `{}`",
            selected.fixture_id, selected.set_label
        );
    }
    output.push_str("\n## Secondary-family confirmation diagnostics\n\n");
    if report.secondary_signals.is_empty() {
        output.push_str("No non-witness comparator rows were available.\n");
    }
    for signal in &report.secondary_signals {
        let _ = writeln!(
            output,
            "- `{}` selected `{}` vs `{}`: `{}/{}/{}` W/T/L",
            signal.fixture_id,
            signal.selected_set,
            signal.comparator_set,
            signal.wins,
            signal.ties,
            signal.losses,
        );
    }
    output.push_str(
        "\n## Complete trial rows\n\n\
         | fixture | split | stream | set | target | violations | iterations | D/P/E | terminal | work S/R/C/B/M/E/V | RNG draws | checked/exact/replay |\n\
         | --- | --- | --- | --- | ---: | ---: | ---: | ---: | --- | --- | ---: | --- |\n",
    );
    for row in &report.rows {
        let _ = writeln!(
            output,
            "| {} | {} | {}:{} | {} | {} | {} | {} | {}/{}/{} | {} | {} | {} | {}/{}/{} |",
            row.fixture_id,
            row.split,
            row.stream.seed(),
            row.stream.label(),
            row.set_label,
            row.reached_target,
            row.best_violations,
            row.iterations,
            row.decided,
            row.passed,
            row.exhausted,
            row.terminal,
            work(&row.work),
            row.rng.draws,
            row.checked,
            row.decided_scopes_exact,
            row.replay_confirmed,
        );
    }
    output
}

fn work(work: &WorkVector) -> String {
    format!(
        "{}/{}/{}/{}/{}/{}/{}",
        work.selection,
        work.realization,
        work.repair_construction,
        work.backend,
        work.materialization,
        work.evaluation,
        work.validation,
    )
}
