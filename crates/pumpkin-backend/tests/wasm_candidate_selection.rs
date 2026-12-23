// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Wasm smoke tests for the Pumpkin candidate-selection backend.

#![cfg(target_arch = "wasm32")]

#[path = "support/canonical_ties.rs"]
mod canonical_tie_support;

use std::{num::NonZeroUsize, time::Duration};

use constraint_solver_core::{
    CandidateConflict, CandidateCost, CandidateCostSource, CandidateRef,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionPoolStatus,
    CandidateSelectionProblem, CandidateSelectionStatus, CandidateTupleCost, CpSolveBudget,
    EntityId,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;
use wasm_bindgen_test::wasm_bindgen_test;

#[path = "support/candidate_request.rs"]
mod candidate_request;
use candidate_request::{pool_report as solve_pool, report as solve_candidate};

const fn pool_up_to(count: usize) -> NonZeroUsize {
    match NonZeroUsize::new(count) {
        Some(value) => value,
        None => NonZeroUsize::MIN,
    }
}

fn wasm_selection_problem(name: &str) -> CandidateSelectionProblem {
    CandidateSelectionProblem::new(name)
        .with_item(CandidateSelectionItem::new(
            "route:a",
            vec![
                CandidateSelectionCandidate::new("path:detour"),
                CandidateSelectionCandidate::new("path:direct"),
            ],
        ))
        .with_item(CandidateSelectionItem::new(
            "route:b",
            vec![
                CandidateSelectionCandidate::new("path:detour"),
                CandidateSelectionCandidate::new("path:direct"),
            ],
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("route:a", "path:direct"),
            CandidateRef::new("route:b", "path:direct"),
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("route:a", "path:detour"),
            "preference:a:detour",
            1,
            4,
            "a detour cost",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("route:a", "path:direct"),
            "preference:a:direct",
            1,
            0,
            "a direct cost",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("route:b", "path:detour"),
            "preference:b:detour",
            1,
            1,
            "b detour cost",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("route:b", "path:direct"),
            "preference:b:direct",
            1,
            0,
            "b direct cost",
        ))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([
                    CandidateRef::new("route:a", "path:detour"),
                    CandidateRef::new("route:b", "path:direct"),
                ])
                .feature("tuple:wasm:detour-direct")
                .weight(1)
                .value(-6)
                .description("tuple reward makes the wasm smoke depend on Pumpkin tuple encoding")
                .sources([CandidateCostSource::new("fixture:wasm-smoke")])
                .build(),
        )
}

#[wasm_bindgen_test]
fn pumpkin_candidate_selection_solves_tiny_problem_under_wasm() {
    let problem = wasm_selection_problem("wasm-tiny-selection");

    let report = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report
            .assignment()
            .as_ref()
            .and_then(|assignment| assignment.get("route:a")),
        Some(&EntityId::from("path:detour"))
    );
    assert_eq!(
        report
            .assignment()
            .as_ref()
            .and_then(|assignment| assignment.get("route:b")),
        Some(&EntityId::from("path:direct"))
    );
    assert_eq!(
        report.score().as_ref().map(|score| score.values()),
        Some([0, -2].as_slice())
    );
}

#[wasm_bindgen_test]
fn pumpkin_candidate_selection_pool_solves_under_wasm() {
    let problem = wasm_selection_problem("wasm-pool-selection");

    let report = solve_pool(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::time_limit(Duration::from_secs(1)),
        pool_up_to(2),
    );

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report.pool_status(),
        CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(report.returned_count(), 2);
    assert_eq!(report.solutions()[0].score().values(), [0, -2]);
    assert_eq!(
        report.solutions()[0].assignment().get("route:a"),
        Some(&EntityId::from("path:detour"))
    );
    assert_eq!(
        report.solutions()[0].assignment().get("route:b"),
        Some(&EntityId::from("path:direct"))
    );
    let pool_metrics = report.pool_metrics();
    let Some(metrics) = pool_metrics.as_ref() else {
        panic!("expected pool phase metrics under wasm");
    };
    assert_eq!(metrics.translation_count, 3);
    assert_eq!(metrics.exclusion_post_count, 3);
    assert_eq!(metrics.solve_count, 9);
}

#[wasm_bindgen_test]
fn pumpkin_candidate_selection_canonical_ties_match_public_id_order_under_wasm() {
    let report = solve_pool(
        &PumpkinCandidateSelectionBackend,
        &canonical_tie_support::problem(),
        CpSolveBudget::unbounded(),
        pool_up_to(3),
    );

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report.pool_status(),
        CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(report.returned_count(), 3);
    assert_eq!(
        report.solutions()[0].assignment().get("item:a"),
        Some(&EntityId::from("candidate:0"))
    );
    assert_eq!(
        report.solutions()[0].assignment().get("item:b"),
        Some(&EntityId::from("candidate:0"))
    );
    assert_eq!(
        report.solutions()[1].assignment().get("item:a"),
        Some(&EntityId::from("candidate:0"))
    );
    assert_eq!(
        report.solutions()[1].assignment().get("item:b"),
        Some(&EntityId::from("candidate:1"))
    );
    canonical_tie_support::assert_matches_expected_projection(&report);
}
