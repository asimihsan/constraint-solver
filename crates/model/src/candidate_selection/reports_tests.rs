// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::OutcomeValidationError;
use super::{CandidateSelectionOutcome, CandidateSelectionPoolReport};
use crate::{
    BackendEvidence, BackendSlot, CandidateCost, CandidateRef, CandidateSelectionBackend as _,
    CandidateSelectionCandidate, CandidateSelectionCommonEvidence, CandidateSelectionItem,
    CandidateSelectionPoolPolicy, CandidateSelectionPoolRequest, CandidateSelectionProblem,
    CandidateSelectionReport, CandidateSelectionResidualEvidence, CandidateSelectionSolveRequest,
    CandidateSelectionStatus, CandidateSelectionTerminalCause, CpSolveBudget,
    SmallCandidateSelectionBackend, ValidatedCandidateModel,
};

fn pool_request(
    capacity: usize,
    policy: CandidateSelectionPoolPolicy,
) -> CandidateSelectionPoolRequest {
    CandidateSelectionPoolRequest::new(
        std::num::NonZeroUsize::new(capacity).expect("test capacities are non-zero"),
        policy,
    )
}

fn unsupported_pool_with(
    request_pool: CandidateSelectionPoolRequest,
    cause: CandidateSelectionTerminalCause,
) -> CandidateSelectionPoolReport {
    let backend = BackendSlot::new(0);
    let problem = CandidateSelectionProblem::new("serde-contract");
    let request = CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(&problem).expect("valid fixture model"))
        .budget(CpSolveBudget::Unbounded)
        .pool(request_pool)
        .build();
    let common = CandidateSelectionCommonEvidence::not_started()
        .backend(backend)
        .problem_shape(request.model().index().problem_shape())
        .pool_request(request.pool())
        .budget(CpSolveBudget::Unbounded)
        .call();
    CandidateSelectionOutcome::unsupported_from_common()
        .problem("serde-contract")
        .common(common)
        .cause(cause)
        .call()
        .into_pool_report()
}

fn unsupported_pool() -> CandidateSelectionPoolReport {
    unsupported_pool_with(
        pool_request(1, CandidateSelectionPoolPolicy::CanonicalAssignmentOrder),
        CandidateSelectionTerminalCause::WorkNotStarted,
    )
}

fn request_in_evidence(evidence: &[BackendEvidence]) -> CandidateSelectionPoolRequest {
    evidence
        .iter()
        .find_map(|event| {
            if let BackendEvidence::CandidateSelectionPoolRequest { request, .. } = event {
                Some(*request)
            } else {
                None
            }
        })
        .expect("report carries pool request evidence")
}

fn completed_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("completed-serde")
        .with_item(CandidateSelectionItem::new(
            "left",
            vec![
                CandidateSelectionCandidate::new("x"),
                CandidateSelectionCandidate::new("y"),
            ],
        ))
        .with_item(CandidateSelectionItem::new(
            "right",
            vec![
                CandidateSelectionCandidate::new("x"),
                CandidateSelectionCandidate::new("y"),
            ],
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("left", "y"),
            "completed-serde:left:y",
            1,
            2,
            "prefer left x",
        ))
}

fn completed_single_report(
    request_pool: CandidateSelectionPoolRequest,
) -> CandidateSelectionReport {
    let problem = completed_problem();
    SmallCandidateSelectionBackend
        .solve_request(
            CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(&problem).expect("valid fixture model"))
                .budget(CpSolveBudget::Unbounded)
                .pool(request_pool)
                .build(),
        )
        .into_report()
}

#[test]
fn invalid_terminal_builder_becomes_typed_construction_failure() {
    let problem = CandidateSelectionProblem::new("invalid-builder");
    let request = CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(&problem).expect("valid model"))
        .budget(CpSolveBudget::Unbounded)
        .build();
    let backend = BackendSlot::new(9);
    let common = CandidateSelectionCommonEvidence::not_started()
        .backend(backend)
        .problem_shape(request.model().index().problem_shape())
        .pool_request(request.pool())
        .budget(request.budget())
        .call();
    let outcome = CandidateSelectionOutcome::infeasible_from_common()
        .problem("invalid-builder")
        .common(common)
        .residual_evidence(CandidateSelectionResidualEvidence::none())
        .call();
    let report = outcome.into_report();
    assert_eq!(report.status(), CandidateSelectionStatus::Unknown);
    assert!(report.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionTerminalCause {
            cause: CandidateSelectionTerminalCause::OutcomeConstruction {
                cause: OutcomeValidationError::TerminalStatus {
                    status: crate::StatusFamily::Infeasible,
                    termination: crate::CandidateSelectionTerminationDisposition::NotStarted,
                },
            },
            ..
        }
    )));
}

fn assert_rejected(mutated: serde_json::Value, label: &str) {
    assert!(
        serde_json::from_value::<CandidateSelectionPoolReport>(mutated).is_err(),
        "{label} mutation must be rejected by the terminal payload validator"
    );
}

fn evidence_index(encoded: &serde_json::Value, variant: &str) -> usize {
    encoded["evidence"]
        .as_array()
        .expect("evidence is an array")
        .iter()
        .position(|entry| entry.get(variant).is_some())
        .unwrap_or_else(|| panic!("fixture carries {variant}"))
}

#[test]
fn pool_serde_rejects_empty_evidence() {
    let mut encoded = serde_json::to_value(unsupported_pool()).expect("pool serializes");
    encoded["evidence"] = serde_json::json!([]);
    assert_rejected(encoded, "empty evidence");
}

#[test]
fn pool_serde_rejects_duplicate_terminal_evidence() {
    let mut encoded = serde_json::to_value(unsupported_pool()).expect("pool serializes");
    let index = evidence_index(&encoded, "CandidateSelectionSearchTermination");
    let duplicate = encoded["evidence"][index].clone();
    encoded["evidence"]
        .as_array_mut()
        .expect("evidence is an array")
        .push(duplicate);
    assert_rejected(encoded, "duplicate evidence");
}

#[test]
fn pool_serde_rejects_duplicate_pool_request_evidence() {
    let mut encoded = serde_json::to_value(unsupported_pool()).expect("pool serializes");
    let index = evidence_index(&encoded, "CandidateSelectionPoolRequest");
    let duplicate = encoded["evidence"][index].clone();
    encoded["evidence"]
        .as_array_mut()
        .expect("evidence is an array")
        .push(duplicate);
    assert_rejected(encoded, "duplicate pool request evidence");
}

#[test]
fn pool_serde_rejects_mismatched_backend_evidence() {
    let mut encoded = serde_json::to_value(unsupported_pool()).expect("pool serializes");
    let index = evidence_index(&encoded, "CandidateSelectionTerminalCause");
    encoded["evidence"][index]["CandidateSelectionTerminalCause"]["backend"] =
        serde_json::json!(1_u32);
    assert_rejected(encoded, "mismatched backend evidence");
}

#[test]
fn pool_serde_requires_every_named_common_evidence_field() {
    for variant in [
        "SolveBudget",
        "SolveBudgetScope",
        "CandidateSelectionProblemShape",
        "CandidateSelectionPoolRequest",
        "CandidateSelectionSearchTermination",
        "CandidateSelectionRetainedContradiction",
        "CandidateSelectionSearchWorkNotStarted",
        "AssignmentsVisitedUnavailable",
    ] {
        let mut encoded = serde_json::to_value(unsupported_pool()).expect("pool serializes");
        let index = evidence_index(&encoded, variant);
        encoded["evidence"]
            .as_array_mut()
            .expect("evidence is an array")
            .remove(index);
        assert_rejected(encoded, variant);
    }
}

#[test]
fn pool_serde_rejects_outer_backend_mutation() {
    let mut encoded = serde_json::to_value(unsupported_pool()).expect("pool serializes");
    encoded["backend"] = serde_json::json!(1_u32);
    assert_rejected(encoded, "outer backend mutation");
}

#[test]
fn pool_serde_rejects_presentation_that_disagrees_with_typed_cause() {
    let mut encoded = serde_json::to_value(unsupported_pool()).expect("pool serializes");
    encoded["status"]["Unsupported"]["reason"] = serde_json::json!("independent message");
    assert_rejected(encoded, "unsupported presentation");
}

#[test]
fn pool_serde_rejects_assignment_count_without_common_evidence() {
    let mut encoded = serde_json::to_value(unsupported_pool()).expect("pool serializes");
    encoded["assignments_visited"] = serde_json::json!(1_u64);
    assert_rejected(encoded, "assignment count without evidence");
}

#[test]
fn pool_serde_rejects_terminal_cardinality_mutation() {
    let mut encoded = serde_json::to_value(unsupported_pool()).expect("pool serializes");
    encoded["returned_count"] = serde_json::json!(1_usize);
    assert_rejected(encoded, "terminal cardinality");
}

#[test]
fn pool_serde_rejects_outer_requested_count_mismatch() {
    let mut encoded = serde_json::to_value(unsupported_pool()).expect("pool serializes");
    encoded["requested_count"] = serde_json::json!(8_usize);
    assert_rejected(encoded, "outer requested count");
}

#[test]
fn unsupported_pool_policy_must_match_common_request() {
    let request = pool_request(8, CandidateSelectionPoolPolicy::CanonicalAssignmentOrder);
    let mut encoded = serde_json::to_value(unsupported_pool_with(
        request,
        CandidateSelectionTerminalCause::UnsupportedPoolPolicy {
            policy: CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        },
    ))
    .expect("pool serializes");
    let index = evidence_index(&encoded, "CandidateSelectionTerminalCause");
    let conflicting_cause = CandidateSelectionTerminalCause::UnsupportedPoolPolicy {
        policy: CandidateSelectionPoolPolicy::AssignmentCoverage,
    };
    encoded["evidence"][index]["CandidateSelectionTerminalCause"]["cause"] =
        serde_json::to_value(&conflicting_cause).expect("cause serializes");
    encoded["status"]["Unsupported"]["reason"] = serde_json::json!(conflicting_cause.to_string());
    assert_rejected(encoded, "conflicting unsupported policy");
}

/// A refusal that names the same policy as the common request is a valid
/// unsupported terminal, proving the negative test is about disagreement.
#[test]
fn unsupported_pool_policy_matching_common_request_round_trips() {
    let request = pool_request(8, CandidateSelectionPoolPolicy::AssignmentCoverage);
    let report = unsupported_pool_with(
        request,
        CandidateSelectionTerminalCause::UnsupportedPoolPolicy {
            policy: CandidateSelectionPoolPolicy::AssignmentCoverage,
        },
    );
    let encoded = serde_json::to_value(&report).expect("pool serializes");
    let decoded: CandidateSelectionPoolReport =
        serde_json::from_value(encoded).expect("matching policy refusal decodes");
    assert_eq!(request_in_evidence(decoded.evidence()), request);
}

#[test]
fn pool_report_round_trip_retains_original_pool_request() {
    for capacity in [1, 8, 32] {
        for policy in [
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        ] {
            let request = pool_request(capacity, policy);
            let report =
                unsupported_pool_with(request, CandidateSelectionTerminalCause::WorkNotStarted);
            let encoded = serde_json::to_value(&report).expect("pool serializes");
            let decoded: CandidateSelectionPoolReport =
                serde_json::from_value(encoded).expect("pool report round trips");
            assert_eq!(request_in_evidence(decoded.evidence()), request);
        }
    }
}

#[test]
fn single_report_round_trip_retains_original_pool_request() {
    for capacity in [1, 8, 32] {
        for policy in [
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        ] {
            let request = pool_request(capacity, policy);
            let report =
                unsupported_pool_with(request, CandidateSelectionTerminalCause::WorkNotStarted)
                    .into_report();
            let encoded = serde_json::to_value(&report).expect("single report serializes");
            let decoded: CandidateSelectionReport =
                serde_json::from_value(encoded).expect("single report round trips");
            assert_eq!(request_in_evidence(decoded.evidence()), request);
        }
    }
}

#[test]
fn completed_single_report_round_trip_retains_original_pool_request() {
    for capacity in [1, 8, 32] {
        for policy in [
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        ] {
            let request = pool_request(capacity, policy);
            let report = completed_single_report(request);
            assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
            assert!(report.assignment().is_some());
            assert!(report.score().is_some());
            assert_eq!(report.assignments_visited(), Some(4));
            let encoded = serde_json::to_value(&report).expect("single report serializes");
            let decoded: CandidateSelectionReport =
                serde_json::from_value(encoded).expect("completed single report round trips");
            assert_eq!(decoded, report);
            assert_eq!(request_in_evidence(decoded.evidence()), request);
        }
    }
}

#[test]
fn pool_serde_preserves_typed_cause_exactly_once() {
    let encoded = serde_json::to_string(&unsupported_pool()).expect("pool serializes");
    let decoded: CandidateSelectionPoolReport =
        serde_json::from_str(&encoded).expect("validated pool deserializes");
    assert_eq!(
        decoded
            .evidence()
            .iter()
            .filter(|entry| matches!(
                entry,
                BackendEvidence::CandidateSelectionTerminalCause { .. }
            ))
            .count(),
        1
    );
}

#[path = "reports_tests/terminal_claims.rs"]
mod terminal_claims;
