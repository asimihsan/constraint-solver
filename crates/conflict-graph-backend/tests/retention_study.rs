// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You may obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Backend parity for the feature-gated retention-mechanism study.

#![cfg(feature = "retention-study")]
#![allow(missing_docs, reason = "integration test has no public API")]
#![expect(clippy::expect_used, reason = "fixed parity fixture must validate")]

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_model::{
    AssignmentCoverageStudyMechanism, BackendEvidence, CandidateCost, CandidateRef,
    CandidateSelectionBackend as _, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionPoolPolicy, CandidateSelectionPoolReport, CandidateSelectionPoolRequest,
    CandidateSelectionProblem, CandidateSelectionSearchWork, CandidateSelectionSolveRequest,
    CpSolveBudget, FeatureKey, ValidatedCandidateModel,
};

fn problem() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("retention-study-parity");
    for item in 0_usize..4_usize {
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("i{item}"),
            ["c0", "c1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
        problem = problem.with_cost(CandidateCost::new(
            CandidateRef::new(format!("i{item}"), "c1"),
            FeatureKey::from(format!("cost-{item}")),
            1,
            1,
            "retention study cost",
        ));
    }
    problem
}

fn request(problem: &CandidateSelectionProblem) -> CandidateSelectionSolveRequest {
    CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("parity model is valid"))
        .budget(CpSolveBudget::Unbounded)
        .pool(CandidateSelectionPoolRequest::new(
            NonZeroUsize::new(4).expect("positive capacity"),
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        ))
        .build()
}

fn work(report: &CandidateSelectionPoolReport) -> CandidateSelectionSearchWork {
    report
        .evidence()
        .iter()
        .find_map(|evidence| {
            let BackendEvidence::CandidateSelectionSearchWork { work, .. } = evidence else {
                return None;
            };
            Some(*work)
        })
        .expect("search work evidence is present")
}

fn without_hamming(mut work: CandidateSelectionSearchWork) -> CandidateSelectionSearchWork {
    work.pool_hamming_evaluations = 0;
    work.pool_hamming_coordinates = 0;
    work
}

#[test]
fn production_incremental_and_original_study_share_one_search_result() {
    let problem = problem();
    let production = ConflictGraphCandidateSelectionBackend
        .solve_request(request(&problem))
        .into_pool_report();
    let incremental = ConflictGraphCandidateSelectionBackend
        .solve_request_for_retention_study(
            request(&problem),
            AssignmentCoverageStudyMechanism::Incremental,
        )
        .into_pool_report();
    let original = ConflictGraphCandidateSelectionBackend
        .solve_request_for_retention_study(
            request(&problem),
            AssignmentCoverageStudyMechanism::OriginalReference,
        )
        .into_pool_report();

    assert_eq!(production.solutions(), incremental.solutions());
    assert_eq!(production.status(), incremental.status());
    assert_eq!(production.pool_status(), incremental.pool_status());
    assert_eq!(work(&production), work(&incremental));

    assert_eq!(incremental.solutions(), original.solutions());
    assert_eq!(incremental.status(), original.status());
    assert_eq!(incremental.pool_status(), original.pool_status());
    assert_eq!(
        without_hamming(work(&incremental)),
        without_hamming(work(&original))
    );
    assert!(work(&original).pool_hamming_evaluations > work(&incremental).pool_hamming_evaluations);
    assert!(work(&original).pool_hamming_coordinates > work(&incremental).pool_hamming_coordinates);
}
