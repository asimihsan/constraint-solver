// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Repair batch contract tests.

#[path = "repair_batch/fingerprint_wire.rs"]
mod fingerprint_wire;

use constraint_solver_core::{
    BackendSlot, CapabilityFeature, CapabilityIssue, CapabilityIssueKind, CpAssignment, EntityId,
    HeuristicRepairBackend, RepairAssignment, RepairBackend, RepairBackendBatchAdapter,
    RepairBackendDispatchReason, RepairBatch, RepairBatchBackend as _, RepairBatchStatus,
    RepairCandidate, RepairCandidateId, RepairCandidates, RepairCapabilities, RepairEvidence,
    RepairFingerprintStatus, RepairPoolStatus, RepairResult, RepairSource, RepairSubproblem,
    SourceLabel, StateFingerprint, ViolationKey,
};

#[path = "support/normalized_score.rs"]
mod normalized_score_support;
use normalized_score_support::normalized_score;

const LEFT: &str = "entity:left";
const RIGHT: &str = "entity:right";
const OUTSIDE: &str = "entity:outside";

#[test]
fn default_batch_adapter_wraps_single_repair_result() {
    let backend = HeuristicRepairBackend;
    let subproblem = repair_subproblem(vec![LEFT, RIGHT]);
    let RepairResult::Repaired {
        assignment,
        score_estimate,
        evidence,
    } = backend.repair(&subproblem)
    else {
        panic!("heuristic repair should produce a repair result");
    };

    let batch = RepairBackendBatchAdapter::new(&backend).repair_batch(&subproblem);

    assert_eq!(batch.status(), RepairBatchStatus::Repaired);
    let candidates = batch.candidates().expect("repaired batch has candidates");
    assert_eq!(candidates.len(), 1);
    let candidate = &candidates.first;
    assert_eq!(
        candidate.id,
        RepairCandidateId::from("heuristic-repair:candidate:0")
    );
    assert_eq!(
        candidate.source.label,
        SourceLabel::from("heuristic-repair")
    );
    assert_eq!(candidate.assignment, assignment);
    assert_eq!(candidate.assignment_fingerprint, assignment.fingerprint());
    assert_eq!(candidate.repair_pool_rank, 0);
    assert_eq!(candidate.score_estimate, score_estimate);
    assert!(candidate.evidence.starts_with(&evidence));
    assert!(
        candidate
            .evidence
            .contains(&RepairEvidence::RepairPoolCandidateRank {
                candidate: RepairCandidateId::from("heuristic-repair:candidate:0"),
                rank: 0,
            })
    );
    assert_eq!(candidate.ignored_assignment_count, 0);
    assert_eq!(
        batch.pool_report().map(|report| report.status),
        Some(RepairPoolStatus::SingleCandidate)
    );
    assert_eq!(
        batch
            .pool_report()
            .map(|report| report.requested_candidate_count),
        Some(8)
    );
}

#[test]
fn repair_candidate_rank_serializes_at_the_portable_maximum() {
    let candidate = RepairCandidate::new(
        "ranked:candidate",
        RepairSource::new("ranked:backend"),
        RepairAssignment::FiniteDomain(CpAssignment::default()),
    )
    .with_repair_pool_rank(u64::MAX);

    let encoded = serde_json::to_value(&candidate).expect("serialize candidate");
    assert_eq!(encoded["repair_pool_rank"], serde_json::json!(u64::MAX));
    let decoded: RepairCandidate = serde_json::from_value(encoded).expect("decode candidate");
    assert_eq!(decoded, candidate);
}

#[test]
fn repair_batch_candidates_scope_assignments_to_free_entities() {
    let backend = OutOfScopeBackend;
    let subproblem = repair_subproblem(vec![LEFT]);

    let batch = RepairBackendBatchAdapter::new(&backend).repair_batch(&subproblem);

    assert_eq!(batch.status(), RepairBatchStatus::Repaired);
    let candidate = &batch
        .candidates()
        .expect("repaired batch has candidates")
        .first;
    let RepairAssignment::FiniteDomain(assignment) = &candidate.assignment else {
        panic!("custom repair backend should return finite-domain assignments");
    };
    assert_eq!(assignment.values.len(), 1);
    assert_eq!(assignment.get(LEFT), Some(1));
    assert_eq!(assignment.get(OUTSIDE), None);
    assert_eq!(candidate.ignored_assignment_count, 1);
    assert!(
        candidate
            .evidence
            .contains(&RepairEvidence::RepairAssignmentScoped { ignored_count: 1 })
    );
}

#[test]
fn repaired_batch_constructor_scopes_native_candidates() {
    let subproblem = repair_subproblem(vec![LEFT]);
    let candidate = RepairCandidate::new(
        "native:candidate",
        RepairSource::new("native:source"),
        RepairAssignment::FiniteDomain(assignment_with_outside_entity()),
    )
    .with_evidence(vec![RepairEvidence::RepairAssignmentScoped {
        ignored_count: 99,
    }]);

    let batch = RepairBatch::repaired(&subproblem, RepairCandidates::one(candidate));

    let scoped_candidate = &batch
        .candidates()
        .expect("repaired batch has candidates")
        .first;
    let RepairAssignment::FiniteDomain(assignment) = &scoped_candidate.assignment else {
        panic!("native batch candidate should stay finite-domain shaped");
    };
    assert_eq!(assignment.values.len(), 1);
    assert_eq!(assignment.get(LEFT), Some(1));
    assert_eq!(scoped_candidate.ignored_assignment_count, 1);
    assert!(
        !scoped_candidate
            .evidence
            .contains(&RepairEvidence::RepairAssignmentScoped { ignored_count: 99 })
    );
    assert!(
        scoped_candidate
            .evidence
            .contains(&RepairEvidence::RepairAssignmentScoped { ignored_count: 1 })
    );
}

#[test]
fn repaired_batch_deduplicates_after_assignment_scoping() {
    let subproblem = repair_subproblem(vec![LEFT]);
    let mut first_assignment = CpAssignment::default();
    first_assignment.insert(EntityId::from(LEFT), 1);
    first_assignment.insert(EntityId::from(OUTSIDE), 2);
    let mut duplicate_after_scope = CpAssignment::default();
    duplicate_after_scope.insert(EntityId::from(LEFT), 1);
    duplicate_after_scope.insert(EntityId::from(OUTSIDE), 3);

    let batch = RepairBatch::repaired(
        &subproblem,
        RepairCandidates::new(
            RepairCandidate::new(
                "candidate:first",
                RepairSource::new("source:first"),
                RepairAssignment::FiniteDomain(first_assignment),
            ),
            vec![RepairCandidate::new(
                "candidate:duplicate",
                RepairSource::new("source:duplicate"),
                RepairAssignment::FiniteDomain(duplicate_after_scope),
            )],
        ),
    );

    assert_eq!(
        batch
            .candidates()
            .expect("deduped batch still has one candidate")
            .len(),
        1
    );
    let pool = batch.pool_report().expect("repaired batch has pool report");
    assert_eq!(pool.returned_candidate_count, 1);
    assert_eq!(pool.deduplicated_candidate_count, 1);
}

#[test]
fn repair_batch_status_maps_non_candidate_results() {
    let subproblem = repair_subproblem(vec![LEFT]);
    let infeasible = RepairBatch::from_repair_result(
        "test-repair",
        &subproblem,
        RepairResult::Infeasible {
            core: vec![ViolationKey::from("violation:hard")],
        },
    );
    assert_eq!(
        infeasible,
        RepairBatch::infeasible(vec![ViolationKey::from("violation:hard")])
    );
    assert_eq!(
        infeasible.infeasible_core(),
        Some([ViolationKey::from("violation:hard")].as_slice())
    );

    let unsupported = RepairBatch::from_repair_result(
        "test-repair",
        &subproblem,
        RepairResult::Unsupported {
            reason: "unsupported fixture".to_owned(),
        },
    );
    assert_eq!(unsupported, RepairBatch::unsupported("unsupported fixture"));
    assert_eq!(
        unsupported.unsupported_reason(),
        Some("unsupported fixture")
    );
    assert_eq!(
        RepairBatch::from_repair_result("test-repair", &subproblem, RepairResult::Timeout),
        RepairBatch::timeout()
    );
}

#[test]
fn repair_source_reports_missing_matching_and_stale_fingerprints() {
    let source = RepairSource::new("worker:one").with_fingerprint("state:a");
    let matching = StateFingerprint::from("state:a");
    let stale = StateFingerprint::from("state:b");

    assert_eq!(
        source.fingerprint_status(Some(&matching)),
        RepairFingerprintStatus::Matching {
            fingerprint: StateFingerprint::from("state:a"),
        }
    );
    assert_eq!(
        source.fingerprint_status(Some(&stale)),
        RepairFingerprintStatus::Stale {
            candidate: StateFingerprint::from("state:a"),
            current: StateFingerprint::from("state:b"),
        }
    );
    assert_eq!(
        source.fingerprint_status(None),
        RepairFingerprintStatus::Missing {
            candidate_present: true,
            current_present: false,
        }
    );
    assert_eq!(
        RepairSource::new("worker:two").fingerprint_status(Some(&matching)),
        RepairFingerprintStatus::Missing {
            candidate_present: false,
            current_present: true,
        }
    );
    assert_eq!(
        RepairSource::new("worker:two").fingerprint_status(None),
        RepairFingerprintStatus::Missing {
            candidate_present: false,
            current_present: false,
        }
    );
}

#[test]
fn repair_batch_serde_requires_assignment_fingerprint() {
    let error = serde_json::from_value::<RepairCandidate>(serde_json::json!({
        "id": "candidate:legacy",
        "source": { "label": "source:legacy" },
        "assignment": { "FiniteDomain": { "values": {} } }
    }))
    .expect_err("candidate without assignment fingerprint should be rejected");

    assert!(error.to_string().contains("assignment_fingerprint"));

    let batch = RepairBatch::timeout();
    let encoded = serde_json::to_string(&batch).expect("batch serializes");
    let decoded: RepairBatch = serde_json::from_str(&encoded).expect("batch deserializes");
    assert_eq!(decoded.status(), RepairBatchStatus::Timeout);
    assert!(decoded.candidates().is_none());
}

#[test]
fn batch_evidence_roundtrips_for_every_terminal_status() {
    let subproblem = repair_subproblem(vec![LEFT]);
    let repaired = RepairBatch::repaired(
        &subproblem,
        RepairCandidates::one(RepairCandidate::new(
            "candidate:evidence",
            RepairSource::new("source:evidence"),
            RepairAssignment::FiniteDomain(CpAssignment::default()),
        )),
    );
    let reason: constraint_solver_model::RepairBackendDispatchReason =
        RepairBackendDispatchReason::PreferredUnsupported {
            preferred_backend: BackendSlot::new(1),
            issues: vec![CapabilityIssue::new(
                CapabilityIssueKind::UnsupportedFeature,
                "fixture feature is unsupported",
                Some(CapabilityFeature::CandidateCosts),
            )],
        };
    let evidence = RepairEvidence::RepairBackendDispatch {
        selected_backend: BackendSlot::new(2),
        reason,
    };
    assert_eq!(
        evidence.label(),
        "repair-backend-dispatch:slot-2:preferred-unsupported:slot-1:issues:1"
    );
    let encoded_evidence = serde_json::to_value(&evidence).expect("dispatch evidence serializes");
    assert_eq!(
        encoded_evidence["RepairBackendDispatch"]["selected_backend"],
        serde_json::json!(2_u32)
    );
    assert_eq!(
        encoded_evidence["RepairBackendDispatch"]["reason"]["preferred_backend"],
        serde_json::json!(1_u32)
    );

    let dispatch_cases = [
        (
            RepairEvidence::RepairBackendDispatch {
                selected_backend: BackendSlot::new(2),
                reason: RepairBackendDispatchReason::Forced,
            },
            "repair-backend-dispatch:slot-2:forced",
        ),
        (
            RepairEvidence::RepairBackendDispatch {
                selected_backend: BackendSlot::new(2),
                reason: RepairBackendDispatchReason::PreferredSupported {
                    preferred_backend: BackendSlot::new(2),
                },
            },
            "repair-backend-dispatch:slot-2:preferred-supported:slot-2",
        ),
        (
            evidence.clone(),
            "repair-backend-dispatch:slot-2:preferred-unsupported:slot-1:issues:1",
        ),
    ];
    for (dispatch, expected_label) in dispatch_cases {
        assert_eq!(dispatch.label(), expected_label);
        let encoded = serde_json::to_vec(&dispatch).expect("dispatch evidence serializes");
        let decoded: RepairEvidence =
            serde_json::from_slice(&encoded).expect("dispatch evidence deserializes");
        assert_eq!(decoded, dispatch);
    }
    serde_json::from_value::<BackendSlot>(serde_json::json!(-1_i32))
        .expect_err("negative backend slots must be rejected");
    serde_json::from_value::<BackendSlot>(serde_json::json!("2"))
        .expect_err("string backend slots must be rejected");
    let batches = [
        repaired,
        RepairBatch::infeasible(vec![ViolationKey::from("violation:evidence")]),
        RepairBatch::unsupported("unsupported evidence fixture"),
        RepairBatch::timeout(),
    ];

    for batch in batches {
        let status = batch.status();
        let with_evidence = batch.with_evidence([evidence.clone()]);
        assert_eq!(with_evidence.status(), status);
        assert_eq!(with_evidence.evidence(), std::slice::from_ref(&evidence));
        let encoded = serde_json::to_vec(&with_evidence).expect("batch evidence serializes");
        let decoded: RepairBatch =
            serde_json::from_slice(&encoded).expect("batch evidence deserializes");
        assert_eq!(decoded, with_evidence);
        assert!(matches!(
            &decoded.evidence()[0],
            RepairEvidence::RepairBackendDispatch {
                selected_backend,
                reason: RepairBackendDispatchReason::PreferredUnsupported {
                    preferred_backend,
                    issues,
                },
            } if *selected_backend == BackendSlot::new(2)
                && *preferred_backend == BackendSlot::new(1)
                && issues[0].kind == CapabilityIssueKind::UnsupportedFeature
        ));
    }
}

#[test]
fn repaired_batch_serde_roundtrip_preserves_candidates_and_default_rest() {
    let candidate = RepairCandidate::new(
        "candidate:first",
        RepairSource::new("source:first"),
        RepairAssignment::FiniteDomain(CpAssignment::default()),
    );
    let mut second_assignment = CpAssignment::default();
    second_assignment.insert(EntityId::from(LEFT), 2);
    let batch = RepairBatch::repaired(
        &repair_subproblem(vec![LEFT]),
        RepairCandidates::new(
            candidate.clone(),
            vec![RepairCandidate::new(
                "candidate:second",
                RepairSource::new("source:second"),
                RepairAssignment::FiniteDomain(second_assignment),
            )],
        ),
    );

    let encoded = serde_json::to_string(&batch).expect("repaired batch serializes");
    let decoded: RepairBatch = serde_json::from_str(&encoded).expect("repaired batch deserializes");
    assert_eq!(
        decoded
            .candidates()
            .expect("decoded repaired batch has candidates")
            .len(),
        2
    );

    let decoded_without_rest: RepairBatch = serde_json::from_value(serde_json::json!({
        "outcome": {
            "Repaired": {
                "pool": {
                    "status": "single-candidate",
                    "requested_candidate_count": 8_usize,
                    "returned_candidate_count": 1_usize,
                    "deduplicated_candidate_count": 0_usize
                },
                "candidates": {
                    "first": candidate
                }
            }
        },
        "evidence": []
    }))
    .expect("repaired batch defaults missing rest to empty");
    assert_eq!(
        decoded_without_rest
            .candidates()
            .expect("decoded repaired batch has candidates")
            .len(),
        1
    );
}

fn repair_subproblem(free_entities: Vec<&str>) -> RepairSubproblem {
    RepairSubproblem::new(
        "repair-batch-fixture",
        free_entities.into_iter().map(EntityId::from).collect(),
        normalized_score(2, 3),
    )
}

fn assignment_with_outside_entity() -> CpAssignment {
    let mut assignment = CpAssignment::default();
    assignment.insert(EntityId::from(LEFT), 1);
    assignment.insert(EntityId::from(OUTSIDE), 2);
    assignment
}

#[derive(Clone, Debug)]
struct OutOfScopeBackend;

impl RepairBackend for OutOfScopeBackend {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        constraint_solver_model::BackendSlot::new(24)
    }
    fn backend_name(&self) -> &'static str {
        "out-of-scope-repair"
    }

    fn capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            finite_domain_variables: true,
            evidence: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair(&self, _subproblem: &RepairSubproblem) -> RepairResult {
        RepairResult::Repaired {
            evidence: Vec::new(),
            assignment: RepairAssignment::FiniteDomain(assignment_with_outside_entity()),
            score_estimate: None,
        }
    }
}
