// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Authoritative archive merge provenance contracts.

use super::super::*;
use crate::{
    EvaluationStatus, LnsDecisionExecutionContext, LnsProposalOriginToken, MultiLevelScore,
    RepairAssignmentFingerprint, RepairCandidateId, ScoreSchema, StateFingerprint,
};

#[test]
fn better_duplicate_replaces_snapshot_score_iteration_and_origin_atomically() {
    let mut archive = LnsArchiveState {
        options: LnsArchiveOptions::elite(2),
        status: LnsArchiveStatus::Enabled,
        entries: Vec::new(),
        non_improving_iterations: 0,
        round_robin_cursor: 0,
        rng: DeterministicRng::with_stream(7, "archive-test"),
        unavailable_reported: false,
    };
    let first = entry(5, 1, "candidate:first");
    archive.upsert_entry(Some("snapshot:first"), first, None, 1);
    let replacement = entry(4, 2, "candidate:replacement");
    let events = archive.upsert_entry(Some("snapshot:replacement"), replacement.clone(), None, 2);

    assert_eq!(archive.entries.len(), 1);
    let retained = &archive.entries[0];
    assert_eq!(retained.snapshot, "snapshot:replacement");
    assert_eq!(retained.report.score, replacement.score);
    assert_eq!(retained.report.accepted_iteration, 2);
    assert_eq!(
        retained.report.originating_proposal,
        replacement.originating_proposal
    );
    assert_eq!(events[0].kind, LnsArchiveEventKind::DuplicateMerged);
    assert_eq!(
        events[0].entry_originating_proposal,
        replacement.originating_proposal
    );
    assert_eq!(events[0].causing_proposal, replacement.originating_proposal);

    let worse = entry(6, 3, "candidate:worse");
    archive.upsert_entry(Some("snapshot:worse"), worse, None, 3);
    assert_eq!(archive.entries[0].snapshot, "snapshot:replacement");
    assert_eq!(
        archive.entries[0].report.originating_proposal,
        replacement.originating_proposal
    );
}

fn entry(soft: i64, iteration: u64, candidate: &str) -> LnsArchiveEntryReport {
    let schema = ScoreSchema::new("archive-origin-test", 1, ["hard", "soft"]).expect("schema");
    let score = MultiLevelScore::from_values(schema, [0, soft])
        .expect("score")
        .evaluated(EvaluationStatus::ModelFeasible);
    LnsArchiveEntryReport {
        fingerprint: StateFingerprint::from("shared:fingerprint"),
        score,
        accepted_iteration: iteration,
        originating_proposal: Some(origin(iteration, candidate)),
        last_selected_iteration: None,
        source_selector: None,
        source_neighborhood: candidate.to_owned(),
        diversity_key: None,
    }
}

fn origin(iteration: u64, candidate: &str) -> LnsProposalOriginToken {
    LnsProposalOriginToken {
        outer_iteration: iteration,
        execution: LnsDecisionExecutionContext::Ordinary,
        phase_instance_ordinal: None,
        trajectory_ordinal: None,
        step_decision_ordinal: 0,
        proposal_ordinal: 0,
        candidate_id: RepairCandidateId::from(candidate.to_owned()),
        assignment_fingerprint: RepairAssignmentFingerprint::from("shared:assignment"),
        repair_pool_rank: 0,
        neighborhood_candidate_id: candidate.to_owned(),
        producing_operator_visit: None,
        domain_evidence: Vec::new(),
    }
}
