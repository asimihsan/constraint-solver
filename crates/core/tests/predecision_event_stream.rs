// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Negative controls for the append-only predecision stream.

#![expect(clippy::expect_used, reason = "contract fixtures fail loudly")]
#![expect(
    clippy::assertions_on_result_states,
    clippy::shadow_unrelated,
    clippy::unnested_or_patterns,
    reason = "adversarial tests intentionally assert rejection classes"
)]

#[path = "support/predecision_event_stream_fixture.rs"]
pub mod fixture;

use constraint_solver_core::{
    DecisionRecordOrdinal, EvaluationStatus, LnsDecisionEvent, LnsDecisionStream,
    LnsDecisionStreamError, LnsPredecisionEvent, MultiLevelScore, PredecisionDomainDisposition,
    PredecisionEventContext, ScoreSchema, SearchRunStartedTransition, SearchStateVisitId,
    SearchStateVisitIdentity,
};
use evidence_stream::{AppendOnlyRecorder, BoundedSink, Sink, SinkDisposition};

fn run_start() -> LnsDecisionEvent {
    let schema = ScoreSchema::new("capture", 1, ["hard"]).expect("schema");
    let score = MultiLevelScore::from_values(schema, [0])
        .expect("score")
        .evaluated(EvaluationStatus::ModelFeasible);
    LnsDecisionEvent::SearchRunStartedTransition(Box::new(SearchRunStartedTransition {
        record_ordinal: DecisionRecordOrdinal(0),
        visit: SearchStateVisitIdentity {
            run_id: "run:capture".to_owned(),
            ordinal: SearchStateVisitId::RUN_START,
        },
        initial_score: score,
        initial_fingerprint: None,
    }))
}

#[test]
fn sink_capacity_zero_is_typed_incomplete_without_losing_canonical_append() {
    let mut recorder =
        AppendOnlyRecorder::new(constraint_solver_core::DisabledLnsDecisionEventSink, 0);
    recorder.append(run_start()).expect("accounting");
    assert_eq!(recorder.events().len(), 1);
    assert_eq!(recorder.accounting().observed(), 1);
    assert_eq!(recorder.accounting().retained(), 0);
    assert_eq!(recorder.accounting().omitted(), 1);
    assert_eq!(
        recorder.accounting().disposition(),
        SinkDisposition::IncompleteCapacity
    );
}

#[test]
fn predecision_context_roundtrips_and_preserves_parent_and_visit_identity() {
    let context = PredecisionEventContext {
        run_id: "run:capture".to_owned(),
        branch_id: "branch:root".to_owned(),
        parent_event_ordinal: Some(DecisionRecordOrdinal(2)),
        visit: SearchStateVisitIdentity {
            run_id: "run:capture".to_owned(),
            ordinal: SearchStateVisitId::RUN_START,
        },
        policy_id: "policy:capture".to_owned(),
        observer_ordinal: 3,
    };
    let decoded: PredecisionEventContext =
        serde_json::from_slice(&serde_json::to_vec(&context).expect("context serialization"))
            .expect("context decoding");
    assert_eq!(decoded, context);
}

#[test]
fn capacity_one_retains_exactly_one_and_accounts_omission() {
    struct Collector;
    impl Sink<LnsDecisionEvent> for Collector {
        fn retain(&mut self, _event: &LnsDecisionEvent) -> bool {
            true
        }
    }
    let mut sink = BoundedSink::new(Collector, 1);
    let event = run_start();
    sink.observe(&event).expect("first observation accounting");
    sink.observe(&event).expect("second observation accounting");
    let accounting = sink.accounting();
    assert_eq!(
        accounting.observed(),
        accounting.retained() + accounting.omitted()
    );
    assert_eq!(accounting.retained(), 1);
    assert_eq!(accounting.omitted(), 1);
}

#[test]
fn full_six_record_chain_is_valid_and_stream_decoding_revalidates_authority() {
    let stream = fixture::stream();
    stream.validate().expect("full predecision chain validates");
    assert_eq!(stream.predecision_events().count(), 6);
    let bytes = serde_json::to_vec(&stream).expect("stream JSON");
    assert_eq!(
        LnsDecisionStream::from_json(&bytes).expect("decode"),
        stream
    );
}

#[test]
fn duplicate_and_reordered_records_fail_closed() {
    let mut duplicate = fixture::stream();
    duplicate.events.insert(2, duplicate.events[1].clone());
    fixture::renumber(&mut duplicate);
    assert!(matches!(
        duplicate.validate(),
        Err(LnsDecisionStreamError::InvalidPredecisionSequence)
            | Err(LnsDecisionStreamError::InvalidPredecisionObserverOrdinal)
    ));

    let mut reordered = fixture::stream();
    reordered.events.swap(1, 2);
    fixture::renumber(&mut reordered);
    assert!(reordered.validate().is_err());
}

#[test]
fn wrong_parent_branch_and_visit_fail_closed() {
    let mut parent = fixture::stream();
    fixture::event_context_mut(&mut parent.events[1]).parent_event_ordinal =
        Some(DecisionRecordOrdinal(99));
    assert!(matches!(
        parent.validate(),
        Err(LnsDecisionStreamError::InvalidPredecisionEvent { .. })
    ));

    let mut branch = fixture::stream();
    fixture::event_context_mut(&mut branch.events[2])
        .branch_id
        .clear();
    assert!(matches!(
        branch.validate(),
        Err(LnsDecisionStreamError::InvalidPredecisionEvent { .. })
    ));

    let mut visit = fixture::stream();
    fixture::event_context_mut(&mut visit.events[3])
        .visit
        .ordinal = SearchStateVisitId(99);
    assert!(matches!(
        visit.validate(),
        Err(LnsDecisionStreamError::InvalidPredecisionEvent { .. })
    ));
}

#[test]
fn nonmonotonic_observer_ordinal_is_rejected() {
    let mut stream = fixture::stream();
    fixture::event_context_mut(&mut stream.events[3]).observer_ordinal = 1;
    assert_eq!(
        stream.validate(),
        Err(LnsDecisionStreamError::InvalidPredecisionObserverOrdinal)
    );
}

#[test]
fn changing_selected_configuration_keeps_run_start_bytes_and_changes_join() {
    let first = fixture::stream_for_config(fixture::CONFIG_ID);
    let second = fixture::stream_for_config("config:alternative");
    let first_start = serde_json::to_vec(&first.events[1]).expect("run-start JSON");
    let second_start = serde_json::to_vec(&second.events[1]).expect("run-start JSON");
    assert_eq!(first_start, second_start);
    assert_ne!(
        serde_json::to_vec(&first.events[2]).expect("selection JSON"),
        serde_json::to_vec(&second.events[2]).expect("selection JSON")
    );
    first.validate().expect("first stream");
    second.validate().expect("second stream");
}

#[test]
fn selected_action_absent_or_inconsistent_is_rejected() {
    let mut stream = fixture::stream();
    let Some(LnsPredecisionEvent::NeighborhoodDomain(record)) =
        fixture::predecision_mut(&mut stream.events[4])
    else {
        panic!("neighborhood record")
    };
    record.selected_action = fixture::action("operator:absent");
    assert!(matches!(
        stream.validate(),
        Err(LnsDecisionStreamError::InvalidPredecisionEvent { .. })
            | Err(LnsDecisionStreamError::InvalidPredecisionJoin)
    ));
}

#[test]
fn tampered_mask_digest_truncation_and_stale_schema_are_rejected_on_decode() {
    let stream = fixture::stream();
    let mut value = serde_json::to_value(&stream).expect("stream value");
    let events = value["events"].as_array_mut().expect("events");
    let record = events[6]["record"]["record"].as_object_mut().expect("pool");
    record.insert("schema_version".into(), serde_json::json!(99_u32));
    assert!(LnsDecisionStream::from_json(&serde_json::to_vec(&value).expect("JSON")).is_err());

    let mut value = serde_json::to_value(&stream).expect("stream value");
    let events = value["events"].as_array_mut().expect("events");
    let digest = events[1]["record"]["record"]["domain"]["digest"]
        .as_array_mut()
        .expect("digest bytes");
    let original = digest[0].as_u64().expect("first digest byte");
    digest[0] = serde_json::json!(original ^ 1);
    assert!(LnsDecisionStream::from_json(&serde_json::to_vec(&value).expect("JSON")).is_err());

    let mut value = serde_json::to_value(&stream).expect("stream value");
    value["schema_version"] = serde_json::json!(12_u32);
    assert!(LnsDecisionStream::from_json(&serde_json::to_vec(&value).expect("JSON")).is_err());
}

#[test]
fn empty_unsupported_and_truncated_dispositions_roundtrip_without_complete_projection() {
    let state = fixture::state();
    let values = [
        PredecisionDomainDisposition::Empty {
            reason: "empty".into(),
        },
        PredecisionDomainDisposition::Unsupported {
            reason: constraint_solver_core::PredecisionUnsupportedReason::CapabilityUnavailable,
        },
        PredecisionDomainDisposition::Truncated {
            declared_bound: 1,
            retained_count: 0,
            omitted_count: 1,
        },
    ];
    for disposition in values {
        let domain = constraint_solver_core::PredecisionSearchConfigurationDomain::seal(
            state.clone(),
            "ordering:roundtrip",
            Vec::new(),
            disposition,
        )
        .expect("public disposition constructor");
        let decoded: constraint_solver_core::PredecisionSearchConfigurationDomain =
            serde_json::from_slice(&serde_json::to_vec(&domain).expect("domain JSON"))
                .expect("domain roundtrip");
        assert_eq!(decoded, domain);
        let authority = constraint_solver_core::PredecisionRunStartAuthority {
            state: state.clone(),
            configurations: decoded,
        };
        assert!(
            authority.validate().is_err(),
            "incomplete disposition is not authority"
        );
    }
}

#[test]
fn removing_each_required_predecision_prefix_record_rejects_the_incomplete_chain() {
    for removed_index in 1..=5 {
        let mut stream = fixture::stream();
        stream.events.remove(removed_index);
        fixture::renumber(&mut stream);
        assert!(
            stream.validate().is_err(),
            "removing predecision event at index {removed_index} must fail"
        );
    }
}

#[test]
fn removing_every_ordinary_operator_visit_rejects_the_predecision_join() {
    let mut stream = fixture::stream();
    stream
        .events
        .retain(|event| !matches!(event, LnsDecisionEvent::OperatorVisit(_)));
    fixture::renumber(&mut stream);

    assert!(matches!(
        stream.validate(),
        Err(LnsDecisionStreamError::InvalidPredecisionJoin)
    ));
}

#[test]
fn state_substitution_with_same_visit_but_new_payload_or_coordinate_fails() {
    let mut payload = fixture::stream();
    let alternate = fixture::state_with_payload(b"capture:other-state", fixture::coordinate());
    let Some(LnsPredecisionEvent::RunStart(record)) =
        fixture::predecision_mut(&mut payload.events[1])
    else {
        panic!("run-start record")
    };
    record.state = alternate;
    assert!(payload.validate().is_err());

    let mut coordinate = fixture::stream();
    let mut changed_coordinate = fixture::coordinate();
    changed_coordinate.outer_iteration = 1;
    let alternate = fixture::state_with_payload(b"capture:canonical-state", changed_coordinate);
    let Some(LnsPredecisionEvent::RunStart(record)) =
        fixture::predecision_mut(&mut coordinate.events[1])
    else {
        panic!("run-start record")
    };
    record.state = alternate;
    assert!(coordinate.validate().is_err());
}

#[test]
fn context_policy_mismatch_is_rejected() {
    let mut stream = fixture::stream();
    fixture::event_context_mut(&mut stream.events[1]).policy_id = "policy:other".into();
    assert!(stream.validate().is_err());
}

#[test]
fn parent_may_anchor_an_earlier_ordinary_run_start_record() {
    let mut stream = fixture::stream();
    for event in &mut stream.events[1..=6] {
        fixture::event_context_mut(event).parent_event_ordinal = Some(DecisionRecordOrdinal(0));
    }
    stream
        .validate()
        .expect("ordinary run-start record is an earlier valid parent");
}

#[test]
fn changing_branch_parent_anchor_and_cross_sibling_parent_fail_closed() {
    let mut branch = fixture::stream();
    let first = fixture::event_context_mut(&mut branch.events[2]);
    first.branch_id = "branch:child".into();
    first.parent_event_ordinal = Some(DecisionRecordOrdinal(1));
    let second = fixture::event_context_mut(&mut branch.events[3]);
    second.branch_id = "branch:child".into();
    second.parent_event_ordinal = Some(DecisionRecordOrdinal(2));
    assert!(branch.validate().is_err());

    let mut sibling = fixture::stream();
    for event in &mut sibling.events[3..=6] {
        let context = fixture::event_context_mut(event);
        context.branch_id = "branch:sibling".into();
        context.parent_event_ordinal = Some(DecisionRecordOrdinal(2));
    }
    assert!(sibling.validate().is_err());
}
