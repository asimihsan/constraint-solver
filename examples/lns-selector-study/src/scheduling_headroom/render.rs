// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Concise human-readable scheduling headroom report.

use std::fmt::Write as _;

use super::types::AnalysisReport;

/// Renders the classification and paired group evidence without hiding invalid rows.
#[must_use]
#[expect(
    clippy::let_underscore_must_use,
    reason = "writing into an owned String is infallible"
)]
pub fn render_markdown(report: &AnalysisReport) -> String {
    let evaluated_sizes = report
        .evaluated_family_sizes
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let mut output = format!(
        "# Scheduling headroom\n\n- Scope: training family sizes `{evaluated_sizes}`; held-out sizes were not evaluated\n- Classification: `{}`\n- Groups meeting threshold: `{}`/`{}`\n- Bootstrap: `{}` resamples on `{}`\n- One-sided lower bound: `{}` bp\n\n",
        report.classification,
        report.threshold_groups,
        report.groups.len(),
        report.bootstrap_resamples,
        report.bootstrap_stream,
        report
            .bootstrap_lower_bound_basis_points
            .map_or_else(|| "unavailable".to_owned(), |value| value.to_string()),
    );
    if !report.diagnostics.is_empty() {
        output.push_str("## Diagnostics\n\n");
        for diagnostic in &report.diagnostics {
            let _ = writeln!(output, "- {diagnostic}");
        }
        output.push('\n');
    }
    output.push_str("## Group-paired confirmation\n\n| group | selected | comparator | best menu | selected loss | comparator loss | regret | improvement (bp) | threshold |\n| --- | --- | --- | --- | ---: | ---: | ---: | ---: | --- |\n");
    for group in &report.groups {
        let _ = writeln!(
            output,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            group.group.group,
            group.selected_set,
            group.comparator_set,
            group.best_confirmed_set,
            group.selected_loss,
            group.comparator_loss,
            group.selected_regret,
            group.improvement_basis_points,
            group.threshold_met,
        );
    }
    output
}
