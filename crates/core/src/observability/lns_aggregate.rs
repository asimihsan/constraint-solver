// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Aggregate metric helpers for LNS observability rows.

use serde::{Deserialize, Serialize};

use crate::{LnsRepairStatus, LnsReport};

use crate::observability::{
    ObjectiveOutcome, ObservabilityMissingReason, ObservedValue, Ratio, RuntimeMetrics,
};

use super::super::common::objective_outcome;

/// Aggregate LNS quality metrics.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsAggregateMetrics {
    /// Fraction of iterations where repair produced candidates.
    pub repair_feasibility_rate: ObservedValue<Ratio>,
    /// Fraction of iterations that selected and applied a candidate.
    pub neighborhood_hit_rate: ObservedValue<Ratio>,
    /// Fraction of iterations that accepted an improving candidate.
    pub accepted_improvement_rate: ObservedValue<Ratio>,
    /// Categorical objective change from seed to best.
    pub objective_outcome: ObjectiveOutcome,
}

impl LnsAggregateMetrics {
    /// Builds aggregate metrics from an LNS report and runtime evidence.
    #[must_use]
    pub fn from_report(report: &LnsReport, runtime: &RuntimeMetrics) -> Self {
        aggregate_metrics(report, runtime)
    }
}

fn aggregate_metrics(report: &LnsReport, _runtime: &RuntimeMetrics) -> LnsAggregateMetrics {
    let counts = aggregate_counts(report);
    LnsAggregateMetrics {
        repair_feasibility_rate: aggregate_ratio(counts.feasible, counts.denominator),
        neighborhood_hit_rate: aggregate_ratio(counts.hits, counts.denominator),
        accepted_improvement_rate: aggregate_ratio(counts.improvements, counts.denominator),
        objective_outcome: objective_outcome(&report.seed_score, &report.best_score),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct AggregateCounts {
    denominator: u64,
    feasible: u64,
    hits: u64,
    improvements: u64,
}

fn aggregate_counts(report: &LnsReport) -> AggregateCounts {
    let mut counts = AggregateCounts {
        denominator: 0,
        feasible: 0,
        hits: 0,
        improvements: 0,
    };
    for iteration in &report.iterations {
        counts.denominator = counts.denominator.saturating_add(1);
        if matches!(
            iteration.repair_status,
            LnsRepairStatus::Built {
                outcome: crate::LnsBuiltRepairStatus::Repaired,
                ..
            }
        ) {
            counts.feasible = counts.feasible.saturating_add(1);
        }
        if iteration.selected_candidate_id.is_some() {
            counts.hits = counts.hits.saturating_add(1);
        }
        if iteration.accepted
            && iteration
                .score_delta
                .as_ref()
                .is_some_and(crate::ScoreDelta::is_improvement)
        {
            counts.improvements = counts.improvements.saturating_add(1);
        }
    }
    counts
}

const fn aggregate_ratio(numerator: u64, denominator: u64) -> ObservedValue<Ratio> {
    if denominator == 0 {
        ObservedValue::unavailable(ObservabilityMissingReason::NotApplicable)
    } else {
        ObservedValue::reported(Ratio::new(numerator, denominator))
    }
}
