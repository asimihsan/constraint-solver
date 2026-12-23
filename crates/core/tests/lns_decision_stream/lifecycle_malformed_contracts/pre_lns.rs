// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Synthetic joined pre-LNS records used by malformed-stream tests.

use constraint_solver_core::*;

pub(super) fn events(
    run_id: &str,
    start: &SearchRunStartedTransition,
) -> (LnsDecisionEvent, LnsDecisionEvent) {
    let parent = OperatorVisitParent::PreLns {
        schedule_slot: 0,
        operator_id: "pre:test".to_owned(),
        semantic_ordinal: 0,
        source_visit: start.visit.clone(),
    };
    let visit = OperatorVisitEvent {
        record_ordinal: DecisionRecordOrdinal(0),
        schema_version: OPERATOR_VISIT_EVENT_SCHEMA_VERSION,
        id: OperatorVisitId {
            run_id: run_id.to_owned(),
            parent: parent.parent_id(),
            parent_visit_ordinal: 0,
        },
        role: SearchOperatorRole::PreLnsHeuristic,
        parent,
        outcome: OperatorVisitOutcome::EligibleNoProposal {
            reason: OperatorVisitNoProposalReason::EmptyBatch,
        },
        domain_evidence: Vec::new(),
        pre_lns_work: Some(work()),
        refinement_work: None,
    };
    let selection = PreLnsSelectionTransition {
        record_ordinal: DecisionRecordOrdinal(0),
        schema_version: PRE_LNS_SELECTION_TRANSITION_SCHEMA_VERSION,
        selection: PreLnsSelectionRecord::NoSelection {
            schema_version: PRE_LNS_SELECTION_SCHEMA_VERSION,
            source_visit: start.visit.clone(),
            producing_operator_visit: visit.id.clone(),
            reason: PreLnsNoSelectionReason::EmptyBatch,
            ledger: PreLnsCandidateLedger {
                normalized_draft_count: 0,
                trial_apply_count: 0,
                entries: Vec::new(),
            },
        },
        resulting_visit: None,
        resulting_score: start.initial_score.clone(),
        resulting_fingerprint: start.initial_fingerprint.clone(),
    };
    (
        LnsDecisionEvent::OperatorVisit(Box::new(visit)),
        LnsDecisionEvent::PreLnsSelectionTransition(Box::new(selection)),
    )
}

fn work() -> OperatorWorkEvidence {
    OperatorWorkEvidence {
        rng: RngEvidence {
            algorithm: RngAlgorithm::Pcg64DxsmBlake3V2,
            seed: 0,
            stream_id: RngStreamId::from("pre-lns:test"),
            draws: 0,
        },
        rng_draws: 0,
        draft_attempts: DraftAttemptMeterEvidence {
            reset_identity: "pre-lns:test".to_owned(),
            maximum: 0,
            requested: 0,
            reserved: 0,
            returned: 0,
            discarded: 0,
            remaining: 0,
            exhausted: true,
        },
    }
}

#[test]
fn an_empty_pre_lns_ledger_cannot_claim_identity_candidates() {
    let mut stream = super::inserted_pre_lns_visit(super::ordinary_stream());
    stream
        .validate()
        .expect("empty-batch baseline is canonical");
    let visit = stream
        .events
        .iter_mut()
        .find_map(super::pre_lns_visit_mut)
        .expect("inserted visit");
    visit.outcome = OperatorVisitOutcome::UnchangedNoOp;
    let reason = stream
        .events
        .iter_mut()
        .find_map(|event| {
            if let LnsDecisionEvent::PreLnsSelectionTransition(transition) = event
                && let PreLnsSelectionRecord::NoSelection { reason, .. } = &mut transition.selection
            {
                Some(reason)
            } else {
                None
            }
        })
        .expect("empty-batch selection reason");
    *reason = PreLnsNoSelectionReason::IdentityOnly;
    assert_eq!(
        stream.validate(),
        Err(LnsDecisionStreamError::InvalidPreLnsSelectionTransition),
        "zero returned drafts cannot claim that identity candidates were returned"
    );
}
