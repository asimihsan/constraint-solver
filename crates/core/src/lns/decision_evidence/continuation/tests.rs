// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::SearchStateVisitId;

const CHECKPOINT_A: &[u8] = b"decoded-checkpoint-a";
const CHECKPOINT_B: &[u8] = b"decoded-checkpoint-b";
const PREFIX_A: &[u8] = b"";
const PREFIX_B: &[u8] = b"opaque-prefix";

fn identity() -> PredecisionContinuationIdentity {
    PredecisionContinuationIdentity {
        run_id: "run-133".to_owned(),
        branch_id: "branch/root".to_owned(),
        parent_event_ordinal: None,
        current_visit: SearchStateVisitIdentity {
            run_id: "run-133".to_owned(),
            ordinal: SearchStateVisitId::RUN_START,
        },
    }
}

fn input(
    generation: u64,
    predecessor: Option<PredecisionContinuationDigest>,
    next_observer_ordinal: u64,
    next_record_ordinal: u64,
) -> PredecisionContinuationInput {
    PredecisionContinuationInput {
        identity: identity(),
        generation,
        predecessor,
        next_observer_ordinal,
        next_record_ordinal: DecisionRecordOrdinal(next_record_ordinal),
    }
}

fn commitment(
    checkpoint: &[u8],
    prefix: &[u8],
    input: PredecisionContinuationInput,
) -> PredecisionContinuationCommitment {
    PredecisionContinuationCommitment::from_materials(checkpoint, prefix, input)
        .expect("valid commitment")
}

fn genesis() -> PredecisionContinuationCommitment {
    commitment(CHECKPOINT_A, PREFIX_A, input(0, None, 0, 0))
}

fn successor(
    current: &PredecisionContinuationCommitment,
    checkpoint: &[u8],
    prefix: &[u8],
    next_observer_ordinal: u64,
    next_record_ordinal: u64,
) -> PredecisionContinuationCommitment {
    commitment(
        checkpoint,
        prefix,
        input(
            current.generation() + 1,
            Some(current.digest().expect("digest")),
            next_observer_ordinal,
            next_record_ordinal,
        ),
    )
}

#[test]
fn empty_prefix_genesis_is_deterministic_and_zero_ordinals_are_valid() {
    let first = genesis();
    let second = genesis();
    assert_eq!(first, second);
    assert_eq!(
        first.to_json().expect("JSON"),
        second.to_json().expect("JSON")
    );
    assert_eq!(first.prefix_byte_length(), 0);
    assert_eq!(first.next_observer_ordinal(), 0);
    assert_eq!(first.next_record_ordinal(), DecisionRecordOrdinal(0));
}

#[test]
fn version_is_checked_before_payload_decoding() {
    let error = PredecisionContinuationCommitment::from_json_materials(
        br#"{"schema_version":2,"identity":"malformed"}"#,
        CHECKPOINT_A,
        PREFIX_A,
    )
    .expect_err("unknown version");
    assert_eq!(
        error,
        PredecisionContinuationError::UnsupportedVersion {
            expected: PREDECISION_CONTINUATION_COMMITMENT_SCHEMA_VERSION,
            actual: 2,
        }
    );
}

#[test]
fn exact_material_substitution_is_rejected() {
    let encoded = genesis().to_json().expect("JSON");
    assert_eq!(
        PredecisionContinuationCommitment::from_json_materials(&encoded, CHECKPOINT_B, PREFIX_A),
        Err(PredecisionContinuationError::CheckpointSubstitution)
    );
    assert_eq!(
        PredecisionContinuationCommitment::from_json_materials(&encoded, CHECKPOINT_A, PREFIX_B),
        Err(PredecisionContinuationError::PrefixSubstitution)
    );
}

#[test]
fn every_bound_coordinate_changes_the_commitment_digest() {
    let base_input = PredecisionContinuationInput {
        identity: PredecisionContinuationIdentity {
            parent_event_ordinal: Some(DecisionRecordOrdinal(0)),
            ..identity()
        },
        generation: 0,
        predecessor: None,
        next_observer_ordinal: 1,
        next_record_ordinal: DecisionRecordOrdinal(2),
    };
    let base = commitment(CHECKPOINT_A, PREFIX_B, base_input.clone());
    let base_digest = base.digest().expect("digest");

    let mut inputs = Vec::new();
    let mut run = base_input.clone();
    run.identity.run_id = "run-other".to_owned();
    run.identity.current_visit.run_id = "run-other".to_owned();
    inputs.push(run);
    let mut branch = base_input.clone();
    branch.identity.branch_id = "branch/other".to_owned();
    inputs.push(branch);
    let mut parent = base_input.clone();
    parent.identity.parent_event_ordinal = Some(DecisionRecordOrdinal(1));
    inputs.push(parent);
    let mut visit = base_input.clone();
    visit.identity.current_visit.ordinal = SearchStateVisitId(1);
    inputs.push(visit);
    let mut observer = base_input.clone();
    observer.next_observer_ordinal = 2;
    inputs.push(observer);
    let mut record = base_input;
    record.next_record_ordinal = DecisionRecordOrdinal(3);
    inputs.push(record);

    for changed in inputs {
        assert_ne!(
            commitment(CHECKPOINT_A, PREFIX_B, changed)
                .digest()
                .expect("changed digest"),
            base_digest
        );
    }
    assert_ne!(
        commitment(CHECKPOINT_B, PREFIX_B, input(0, None, 1, 2)).checkpoint_digest(),
        base.checkpoint_digest()
    );
    assert_ne!(
        commitment(CHECKPOINT_A, b"opaque-prefix-2", input(0, None, 1, 2)).prefix_digest(),
        base.prefix_digest()
    );
}

#[test]
fn identity_parent_chain_and_ordinal_shapes_fail_closed() {
    let mut empty_run = input(0, None, 0, 0);
    empty_run.identity.run_id.clear();
    assert_eq!(
        PredecisionContinuationCommitment::from_materials(CHECKPOINT_A, PREFIX_A, empty_run),
        Err(PredecisionContinuationError::EmptyIdentity)
    );

    let mut foreign_visit = input(0, None, 0, 0);
    foreign_visit.identity.current_visit.run_id = "foreign".to_owned();
    assert_eq!(
        PredecisionContinuationCommitment::from_materials(CHECKPOINT_A, PREFIX_A, foreign_visit),
        Err(PredecisionContinuationError::RunMismatch)
    );

    let mut dangling_parent = input(0, None, 0, 0);
    dangling_parent.identity.parent_event_ordinal = Some(DecisionRecordOrdinal(0));
    assert_eq!(
        PredecisionContinuationCommitment::from_materials(CHECKPOINT_A, PREFIX_A, dangling_parent),
        Err(PredecisionContinuationError::InvalidParentOrdinal)
    );

    for invalid in [
        input(0, Some(genesis().digest().expect("digest")), 0, 0),
        input(1, None, 0, 0),
    ] {
        assert_eq!(
            PredecisionContinuationCommitment::from_materials(CHECKPOINT_A, PREFIX_A, invalid),
            Err(PredecisionContinuationError::InvalidHashChain)
        );
    }

    for invalid in [input(0, None, u64::MAX, 0), input(0, None, 0, u64::MAX)] {
        assert_eq!(
            PredecisionContinuationCommitment::from_materials(CHECKPOINT_A, PREFIX_A, invalid),
            Err(PredecisionContinuationError::OrdinalOverflow)
        );
    }
}

#[test]
fn one_shot_head_rejects_duplicate_wrong_head_and_wrong_permit() {
    let current = genesis();
    let expected = current.digest().expect("digest");
    let mut head = PredecisionContinuationHead::new(current.clone());
    let permit = head.claim(expected).expect("first claim");
    assert_eq!(
        head.claim(expected).err(),
        Some(PredecisionContinuationError::DuplicateClaim)
    );

    let mut other = PredecisionContinuationHead::new(current);
    let next = successor(other.current(), CHECKPOINT_B, PREFIX_A, 0, 0);
    assert_eq!(
        other.commit(permit, next),
        Err(PredecisionContinuationError::WrongPermit)
    );
    assert_eq!(
        other.claim(PredecisionContinuationDigest([7; 32])).err(),
        Some(PredecisionContinuationError::WrongHead)
    );
}

#[test]
fn equal_ordinals_can_advance_with_changed_checkpoint() {
    let mut head = PredecisionContinuationHead::new(genesis());
    let permit = head
        .claim(head.current().digest().expect("digest"))
        .expect("claim");
    let next = successor(head.current(), CHECKPOINT_B, PREFIX_A, 0, 0);
    head.commit(permit, next.clone()).expect("advance");
    assert_eq!(head.current(), &next);
    assert_eq!(head.current().generation(), 1);
}

#[test]
fn successor_rejects_stale_generation_predecessor_and_rollbacks() {
    let current = commitment(CHECKPOINT_A, PREFIX_B, input(0, None, 3, 4));

    let stale = commitment(
        CHECKPOINT_B,
        PREFIX_B,
        input(2, Some(current.digest().expect("digest")), 3, 4),
    );
    assert_eq!(
        validate_successor(&current, &stale),
        Err(PredecisionContinuationError::InvalidSuccessor)
    );

    let wrong_predecessor = commitment(
        CHECKPOINT_B,
        PREFIX_B,
        input(1, Some(PredecisionContinuationDigest([9; 32])), 3, 4),
    );
    assert_eq!(
        validate_successor(&current, &wrong_predecessor),
        Err(PredecisionContinuationError::InvalidSuccessor)
    );

    for rollback in [
        successor(&current, CHECKPOINT_B, PREFIX_B, 2, 4),
        successor(&current, CHECKPOINT_B, PREFIX_B, 3, 3),
        successor(&current, CHECKPOINT_B, b"x", 3, 4),
    ] {
        assert_eq!(
            validate_successor(&current, &rollback),
            Err(PredecisionContinuationError::OrdinalRollback)
        );
    }
}

#[test]
fn generation_overflow_and_whole_object_replacement_need_trusted_head() {
    let maximum = commitment(
        CHECKPOINT_A,
        PREFIX_A,
        input(u64::MAX, Some(PredecisionContinuationDigest([1; 32])), 0, 0),
    );
    let candidate = commitment(CHECKPOINT_B, PREFIX_A, input(0, None, 0, 0));
    assert_eq!(
        validate_successor(&maximum, &candidate),
        Err(PredecisionContinuationError::GenerationOverflow)
    );

    let forged = commitment(CHECKPOINT_B, PREFIX_B, input(0, None, 0, 0));
    let mut head = PredecisionContinuationHead::new(genesis());
    assert_eq!(
        head.claim(forged.digest().expect("digest")).err(),
        Some(PredecisionContinuationError::WrongHead)
    );
}

#[test]
fn malformed_digest_and_invalid_successor_release_fail_closed() {
    let mut value: serde_json::Value =
        serde_json::from_slice(&genesis().to_json().expect("JSON")).expect("value");
    value["checkpoint_digest"] = serde_json::Value::Array(vec![serde_json::Value::from(0_u64); 32]);
    let encoded = serde_json::to_vec(&value).expect("mutated JSON");
    assert_eq!(
        PredecisionContinuationCommitment::from_json_materials(&encoded, CHECKPOINT_A, PREFIX_A),
        Err(PredecisionContinuationError::ZeroDigest)
    );

    let mut head = PredecisionContinuationHead::new(genesis());
    let expected = head.current().digest().expect("digest");
    let permit = head.claim(expected).expect("claim");
    let stale = commitment(CHECKPOINT_B, PREFIX_A, input(2, Some(expected), 0, 0));
    assert_eq!(
        head.commit(permit, stale),
        Err(PredecisionContinuationError::InvalidSuccessor)
    );
    let retry = head
        .claim(expected)
        .expect("failed transition released claim");
    head.cancel(retry).expect("cancel");
}
