// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Isolated operator-visit identity and validation contracts.

use constraint_solver_core::{
    DOMAIN_EVIDENCE_REF_SCHEMA_VERSION, DomainEvidenceDigest, DomainEvidenceDigestAlgorithm,
    DomainEvidenceDigestEncoding, DomainEvidenceRef, LnsEvidencePolicyConfig,
    OPERATOR_VISIT_EVENT_SCHEMA_VERSION, OperatorVisitEvent, OperatorVisitId, OperatorVisitOutcome,
    OperatorVisitParent, OperatorVisitParentId, OperatorVisitSequence,
    OperatorVisitValidationError, PreRefinementCandidateOccurrence, RefinementPathStep,
    RepairAssignmentFingerprint, RepairCandidateId, SearchOperatorRole, SearchStateVisitId,
    SearchStateVisitIdentity,
};

fn event(ordinal: u64) -> OperatorVisitEvent {
    let parent = OperatorVisitParent::PreLns {
        schedule_slot: 2,
        operator_id: "seed:polish".to_owned(),
        semantic_ordinal: 0,
        source_visit: SearchStateVisitIdentity {
            run_id: "run:test".to_owned(),
            ordinal: SearchStateVisitId::RUN_START,
        },
    };
    OperatorVisitEvent {
        record_ordinal: constraint_solver_core::DecisionRecordOrdinal(0),
        schema_version: OPERATOR_VISIT_EVENT_SCHEMA_VERSION,
        id: OperatorVisitId {
            run_id: "run:test".to_owned(),
            parent: parent.parent_id(),
            parent_visit_ordinal: ordinal,
        },
        role: SearchOperatorRole::PreLnsHeuristic,
        parent,
        outcome: OperatorVisitOutcome::UnchangedNoOp,
        domain_evidence: Vec::new(),
        pre_lns_work: Some(constraint_solver_core::OperatorWorkEvidence {
            rng: constraint_solver_core::RngEvidence {
                algorithm: constraint_solver_core::RngAlgorithm::Pcg64DxsmBlake3V2,
                seed: 0,
                stream_id: constraint_solver_core::RngStreamId::from("pre-lns:test"),
                draws: 0,
            },
            rng_draws: 0,
            draft_attempts: constraint_solver_core::DraftAttemptMeterEvidence {
                reset_identity: "pre-lns:test".to_owned(),
                maximum: 0,
                requested: 0,
                reserved: 0,
                returned: 0,
                discarded: 0,
                remaining: 0,
                exhausted: true,
            },
        }),
        refinement_work: None,
    }
}

fn evidence(bytes: u64) -> DomainEvidenceRef {
    DomainEvidenceRef {
        schema_version: DOMAIN_EVIDENCE_REF_SCHEMA_VERSION,
        evidence_kind: "layout-quality".to_owned(),
        evidence_schema_version: 1,
        subject_id: "subject:a".to_owned(),
        payload_digest: DomainEvidenceDigest {
            algorithm: DomainEvidenceDigestAlgorithm::Sha256,
            encoding: DomainEvidenceDigestEncoding::LowerHex,
            value: "ab".repeat(32),
        },
        payload_bytes: bytes,
        subject_count: 1,
    }
}

#[test]
fn parent_local_ordinals_are_gap_free_and_independent() {
    let policy = LnsEvidencePolicyConfig::default();
    let mut sequence = OperatorVisitSequence::default();
    sequence.observe(&event(0), &policy).unwrap();
    sequence.observe(&event(1), &policy).unwrap();

    let mut other = event(0);
    other.id.parent = OperatorVisitParentId::PreLns {
        operator_id: "seed:other".to_owned(),
        semantic_ordinal: 0,
    };
    if let OperatorVisitParent::PreLns { operator_id, .. } = &mut other.parent {
        *operator_id = "seed:other".to_owned();
    }
    sequence.observe(&other, &policy).unwrap();
}

#[test]
fn sequence_rejects_skipped_parent_local_ordinal() {
    let error = OperatorVisitSequence::default()
        .observe(&event(1), &LnsEvidencePolicyConfig::default())
        .unwrap_err();
    assert_eq!(
        error,
        OperatorVisitValidationError::NonCanonicalParentOrdinal {
            expected: 0,
            actual: 1,
        }
    );
}

#[test]
fn visit_rejects_cross_run_parent_and_role_mismatches() {
    let policy = LnsEvidencePolicyConfig::default();
    let mut cross_run = event(0);
    cross_run.id.run_id = "run:other".to_owned();
    assert_eq!(
        OperatorVisitSequence::default()
            .observe(&cross_run, &policy)
            .unwrap_err(),
        OperatorVisitValidationError::CrossRunIdentity
    );

    let mut wrong_parent = event(0);
    wrong_parent.id.parent = OperatorVisitParentId::PreLns {
        operator_id: "seed:wrong".to_owned(),
        semantic_ordinal: 9,
    };
    assert_eq!(
        OperatorVisitSequence::default()
            .observe(&wrong_parent, &policy)
            .unwrap_err(),
        OperatorVisitValidationError::ParentIdentityMismatch
    );

    let mut wrong_role = event(0);
    wrong_role.role = SearchOperatorRole::ProposalRefinement;
    assert_eq!(
        OperatorVisitSequence::default()
            .observe(&wrong_role, &policy)
            .unwrap_err(),
        OperatorVisitValidationError::RoleParentMismatch
    );
}

#[test]
fn visit_rejects_empty_identity_and_zero_realization() {
    let policy = LnsEvidencePolicyConfig::default();
    let mut empty_id = event(0);
    empty_id.id.run_id.clear();
    if let OperatorVisitParent::PreLns { source_visit, .. } = &mut empty_id.parent {
        source_visit.run_id.clear();
    }
    assert_eq!(
        OperatorVisitSequence::default()
            .observe(&empty_id, &policy)
            .unwrap_err(),
        OperatorVisitValidationError::EmptyIdentity
    );

    let mut empty_realization = event(0);
    empty_realization.outcome = OperatorVisitOutcome::CandidatesRealized { proposal_count: 0 };
    assert_eq!(
        OperatorVisitSequence::default()
            .observe(&empty_realization, &policy)
            .unwrap_err(),
        OperatorVisitValidationError::ZeroRealizedCandidates
    );
}

#[test]
fn visit_aggregates_domain_evidence_limits() {
    let policy = LnsEvidencePolicyConfig {
        max_referenced_payload_bytes_per_visit: 10,
        ..LnsEvidencePolicyConfig::default()
    };
    let mut visit = event(0);
    visit.domain_evidence = vec![evidence(6), evidence(6)];
    assert_eq!(
        OperatorVisitSequence::default()
            .observe(&visit, &policy)
            .unwrap_err(),
        OperatorVisitValidationError::DomainEvidenceBytesExceeded {
            actual: 12,
            maximum: 10,
        }
    );
}

#[test]
fn refinement_parent_projection_preserves_typed_path() {
    let candidate = PreRefinementCandidateOccurrence {
        source_candidate_id: RepairCandidateId::from("candidate:a"),
        source_pool_rank: 4,
        source_assignment_fingerprint: RepairAssignmentFingerprint::from("assignment:a"),
        refinement_path: vec![RefinementPathStep {
            schedule_slot: 1,
            visit_ordinal: 2,
            child_ordinal: 3,
        }],
    };
    let parent = OperatorVisitParent::ProposalRefinement {
        candidate: candidate.clone(),
        schedule_slot: 5,
        operator_id: "refiner:smooth".to_owned(),
        source_visit: SearchStateVisitIdentity {
            run_id: "run:test".to_owned(),
            ordinal: SearchStateVisitId(7),
        },
    };
    assert_eq!(
        parent.parent_id(),
        OperatorVisitParentId::ProposalRefinement {
            candidate,
            schedule_slot: 5,
        }
    );
}
