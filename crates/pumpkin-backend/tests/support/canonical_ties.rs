// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared native/Wasm canonical-tie fixture and deterministic projection.

#![allow(
    unreachable_pub,
    clippy::expect_used,
    clippy::default_numeric_fallback,
    clippy::too_many_lines,
    reason = "this support module is included by separate native and Wasm integration crates"
)]

use constraint_solver_core::{
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionPoolReport,
    CandidateSelectionProblem,
};

pub fn problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("canonical-ties-cross-target")
        .with_item(CandidateSelectionItem::new(
            "item:b",
            vec![
                CandidateSelectionCandidate::new("candidate:2"),
                CandidateSelectionCandidate::new("candidate:0"),
                CandidateSelectionCandidate::new("candidate:1"),
            ],
        ))
        .with_item(CandidateSelectionItem::new(
            "item:a",
            vec![
                CandidateSelectionCandidate::new("candidate:1"),
                CandidateSelectionCandidate::new("candidate:2"),
                CandidateSelectionCandidate::new("candidate:0"),
            ],
        ))
}

fn deterministic_projection(report: &CandidateSelectionPoolReport) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "problem": report.problem(),
        "backend": report.backend(),
        "status": report.status(),
        "pool_status": report.pool_status(),
        "requested_count": report.requested_count(),
        "returned_count": report.returned_count(),
        "solutions": report.solutions(),
        "evidence": report.evidence(),
    }))
    .expect("canonical tie projection serializes")
}

pub fn assert_matches_expected_projection(report: &CandidateSelectionPoolReport) {
    let projection = deterministic_projection(report);
    let expected = serde_json::json!({
        "backend": 1,
        "evidence": [
            { "SolveBudget": { "budget": "Unbounded" } },
            { "SolveBudgetScope": { "scope": "whole-request" } },
            { "CandidateSelectionProblemShape": {
                "backend": 1,
                "shape": {
                    "candidate_count": 6,
                    "cartesian_product": "9",
                    "conflict_count": 0,
                    "cost_count": 0,
                    "cross_item_component_sizes": [1, 1],
                    "cross_item_conflict_count": 0,
                    "domain_histogram": [0, 0, 0, 2],
                    "item_count": 2,
                    "max_domain_width": 3,
                    "min_domain_width": 3,
                    "same_item_redundant_conflict_count": 0,
                    "self_conflict_count": 0,
                    "tuple_cost_count": 0,
                }
            } },
            { "CandidateSelectionPoolRequest": {
                "backend": 1,
                "request": { "capacity": 3, "policy": "CanonicalAssignmentOrder" }
            } },
            { "CandidateSelectionSearchTermination": {
                "backend": 1,
                "disposition": { "Terminated": "GoalSatisfied" }
            } },
            { "CandidateSelectionRetainedContradiction": {
                "backend": 1,
                "retained": { "Absent": "CountersUnavailable" }
            } },
            { "CandidateSelectionSearchWorkUnavailable": { "backend": 1 } },
            { "AssignmentsVisitedUnavailable": { "backend": 1 } },
            { "EncodingMetric": { "backend": 1, "count": 2, "metric": "Items" } },
            { "EncodingMetric": { "backend": 1, "count": 6, "metric": "Candidates" } },
            { "EncodingMetric": { "backend": 1, "count": 0, "metric": "Conflicts" } },
            { "EncodingMetric": { "backend": 1, "count": 0, "metric": "Costs" } },
            { "EncodingMetric": { "backend": 1, "count": 0, "metric": "TupleCosts" } },
            { "ObjectivePresence": { "backend": 1, "present": false } },
            { "EncodingKind": { "backend": 1, "kind": "DenseOrdinals" } },
            { "CandidateSelectionCanonicalization": {
                "backend": 1,
                "completed_levels": 2,
                "semantic_subsolves": 0,
                "state": "complete",
                "tie_break_subsolves": 2,
                "total_levels": 2
            } }
        ],
        "pool_status": "truncated",
        "problem": "canonical-ties-cross-target",
        "requested_count": 3,
        "returned_count": 3,
        "solutions": [
            {
                "assignment": { "choices": {
                    "item:a": "candidate:0", "item:b": "candidate:0"
                } },
                "rank": 0,
                "score": {
                    "schema": { "identity": {
                        "levels": ["violations", "cost"],
                        "name": "constraint-solver:candidate-selection-estimate",
                        "version": 1
                    } },
                    "terms": [],
                    "values": [0, 0]
                }
            },
            {
                "assignment": { "choices": {
                    "item:a": "candidate:0", "item:b": "candidate:1"
                } },
                "rank": 1,
                "score": {
                    "schema": { "identity": {
                        "levels": ["violations", "cost"],
                        "name": "constraint-solver:candidate-selection-estimate",
                        "version": 1
                    } },
                    "terms": [],
                    "values": [0, 0]
                }
            },
            {
                "assignment": { "choices": {
                    "item:a": "candidate:0", "item:b": "candidate:2"
                } },
                "rank": 2,
                "score": {
                    "schema": { "identity": {
                        "levels": ["violations", "cost"],
                        "name": "constraint-solver:candidate-selection-estimate",
                        "version": 1
                    } },
                    "terms": [],
                    "values": [0, 0]
                }
            }
        ],
        "status": "Optimal"
    });
    let actual = serde_json::from_str::<serde_json::Value>(&projection)
        .expect("canonical tie projection is valid JSON");
    assert_eq!(
        actual, expected,
        "native and real-browser Wasm must serialize the expected canonical tie result:\n{projection}"
    );
}
