// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Single human-report projection shared by publication and conformance.

use std::fmt::Write as _;

use crate::aggregate::{PairwiseAggregate, Verdict};
use crate::protocol::PREDICTIONS;
use crate::report::{RunRow, StudyTerminal};

/// Renders the complete human report from retained rows and aggregates.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "formatting into an owned String is infallible"
)]
pub fn render_report(rows: &[RunRow], aggregates: &[PairwiseAggregate]) -> String {
    let mut report = String::from(
        "# Destroy-set selector study\n\n\
         Protocol: `destroy-set-selector-study-v1`. These measurements compare whole \
         selector-plus-repair compositions because the arms consume different \
         numbers of draws from their shared selector/repair RNG stream. Wall time \
         is diagnostic and never ranks an endpoint.\n\n\
         ## Comparison hypotheses\n\n",
    );
    for prediction in PREDICTIONS {
        writeln!(report, "- {prediction}").expect("writing to a String cannot fail");
    }
    report.push_str(
        "\n## Per-seed rows\n\nEvery retained row appears before aggregates. \
         `quality` is empty for satisfaction fixtures and ordered as \
         `[worst_overshoot, preference_violations]` for scheduling.\n\n\
         | fixture | seed | arm | terminal | terminal iteration | target | violations | quality | probes | evaluations | passes | no-ops | wall ns |\n\
         |---|---:|---|---|---:|---:|---:|---|---:|---:|---:|---:|---:|\n",
    );
    for row in rows {
        let quality = row
            .best_quality
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let target = row
            .target_iteration
            .map_or_else(|| "-".to_owned(), |value| value.to_string());
        writeln!(
            report,
            "| {} | {} | {} | {} | {} | {} | {} | [{}] | {} | {} | {} | {} | {} |",
            row.fixture_id,
            row.search_seed,
            row.arm_label(),
            terminal_name(row.terminal),
            row.terminal_iteration,
            target,
            row.best_violations,
            quality,
            row.probes,
            row.evaluations,
            row.passes,
            row.noops,
            row.wall_time_ns,
        )
        .expect("writing to a String cannot fail");
    }
    report.push_str(
        "\n## Ordered paired aggregates\n\nThe specified descriptive band calls \
         net paired advantage from -0.10 through +0.10 inclusive a rough tie; \
         it is not a significance claim.\n\n\
         | fixture | left | right | wins | ties | losses | verdict |\n\
         |---|---|---|---:|---:|---:|---|\n",
    );
    for aggregate in aggregates {
        let verdict = match aggregate.verdict {
            Verdict::Beats => "beats",
            Verdict::RoughlyTies => "roughly-ties",
            Verdict::Loses => "loses",
        };
        writeln!(
            report,
            "| {} | {} | {} | {} | {} | {} | {} |",
            aggregate.fixture_id,
            aggregate.left_arm,
            aggregate.right_arm,
            aggregate.wins,
            aggregate.ties,
            aggregate.losses,
            verdict,
        )
        .expect("writing to a String cannot fail");
    }
    report.push_str(
        "\n## Evidence boundary\n\nEvaluations are run-start plus decided events; passes \
         are lifecycle `Passed` events; probes come from a fresh `ProbeMeter`; exact \
         no-ops come from the study-local repair decorator. The study does not claim \
         selected-variable reach, repair-stage work, selector overhead, or \
         action/outcome learning. The scheduling arity ablation is scheduling-only.\n",
    );
    report
}

fn terminal_name(terminal: StudyTerminal) -> &'static str {
    match terminal {
        StudyTerminal::BudgetExhausted => "budget-exhausted",
        StudyTerminal::ProposerExhausted { .. } => "proposer-exhausted",
        StudyTerminal::FeasibilityReached { .. } => "feasibility-reached",
        StudyTerminal::TargetReached { .. } => "target-reached",
        StudyTerminal::Abandoned { .. } => "abandoned",
        StudyTerminal::Stagnated { .. } => "stagnated",
        StudyTerminal::ContractViolation => "contract-violation",
    }
}
