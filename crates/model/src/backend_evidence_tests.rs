// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::{
    BackendEvidence, BackendSlot, CandidateSelectionBackendFailurePhase,
    CandidateSelectionSearchCause, CandidateSelectionSearchInvariant, CandidateSelectionSearchWork,
    CandidateSelectionSearchWorkCounter, CandidateSelectionSearchWorkError,
};
use crate::{CandidateSelectionDomainWidth, CapabilityFeature, CapabilityIssue};

#[test]
fn backend_slot_is_dense_copy_identity() {
    let slot = BackendSlot::new(7);
    let copied = slot;
    assert_eq!(slot, copied);
    assert_eq!(slot.get(), 7);
    assert_eq!(slot.to_string(), "7");
    assert_eq!(
        serde_json::to_value(slot).expect("slot serializes"),
        serde_json::json!(7_u32)
    );
}

#[test]
fn search_work_checked_counters_fail_closed_on_overflow() {
    for counter in [
        CandidateSelectionSearchWorkCounter::BranchingCycles,
        CandidateSelectionSearchWorkCounter::PropagationCycles,
        CandidateSelectionSearchWorkCounter::Decisions,
        CandidateSelectionSearchWorkCounter::CandidateTrials,
        CandidateSelectionSearchWorkCounter::SingletonPropagations,
        CandidateSelectionSearchWorkCounter::ConflictMaskApplications,
        CandidateSelectionSearchWorkCounter::ArcRevisions,
        CandidateSelectionSearchWorkCounter::SupportWordsExamined,
        CandidateSelectionSearchWorkCounter::ArcQueueInsertions,
        CandidateSelectionSearchWorkCounter::RemovedValues,
        CandidateSelectionSearchWorkCounter::EmptyDomainPrunes,
        CandidateSelectionSearchWorkCounter::CompletedAssignments,
        CandidateSelectionSearchWorkCounter::Backtracks,
    ] {
        assert_counter_overflow(counter);
    }
}

fn assert_counter_overflow(counter: CandidateSelectionSearchWorkCounter) {
    let mut work = maxed_work(counter);
    let error = work
        .checked_add(counter, 1)
        .expect_err("counter overflow must be reported");
    assert_eq!(
        error,
        CandidateSelectionSearchWorkError {
            counter,
            current: u64::MAX,
            increment: 1,
        }
    );
    assert_eq!(counter_value(&work, counter), u64::MAX);
}

fn maxed_work(counter: CandidateSelectionSearchWorkCounter) -> CandidateSelectionSearchWork {
    let mut work = CandidateSelectionSearchWork::default();
    match counter {
        CandidateSelectionSearchWorkCounter::BranchingCycles => work.branching_cycles = u64::MAX,
        CandidateSelectionSearchWorkCounter::PropagationCycles => {
            work.propagation_cycles = u64::MAX;
        }
        CandidateSelectionSearchWorkCounter::Decisions => work.decisions = u64::MAX,
        CandidateSelectionSearchWorkCounter::CandidateTrials => work.candidate_trials = u64::MAX,
        CandidateSelectionSearchWorkCounter::SingletonPropagations => {
            work.singleton_propagations = u64::MAX;
        }
        CandidateSelectionSearchWorkCounter::ConflictMaskApplications => {
            work.conflict_mask_applications = u64::MAX;
        }
        CandidateSelectionSearchWorkCounter::ArcRevisions => work.arc_revisions = u64::MAX,
        CandidateSelectionSearchWorkCounter::SupportWordsExamined => {
            work.support_words_examined = u64::MAX;
        }
        CandidateSelectionSearchWorkCounter::ArcQueueInsertions => {
            work.arc_queue_insertions = u64::MAX;
        }
        CandidateSelectionSearchWorkCounter::RemovedValues => work.removed_values = u64::MAX,
        CandidateSelectionSearchWorkCounter::EmptyDomainPrunes => {
            work.empty_domain_prunes = u64::MAX;
        }
        CandidateSelectionSearchWorkCounter::CompletedAssignments => {
            work.completed_assignments = u64::MAX;
        }
        CandidateSelectionSearchWorkCounter::Backtracks => work.backtracks = u64::MAX,
    }
    work
}

fn counter_value(
    work: &CandidateSelectionSearchWork,
    counter: CandidateSelectionSearchWorkCounter,
) -> u64 {
    match counter {
        CandidateSelectionSearchWorkCounter::BranchingCycles => work.branching_cycles,
        CandidateSelectionSearchWorkCounter::PropagationCycles => work.propagation_cycles,
        CandidateSelectionSearchWorkCounter::Decisions => work.decisions,
        CandidateSelectionSearchWorkCounter::CandidateTrials => work.candidate_trials,
        CandidateSelectionSearchWorkCounter::SingletonPropagations => work.singleton_propagations,
        CandidateSelectionSearchWorkCounter::ConflictMaskApplications => {
            work.conflict_mask_applications
        }
        CandidateSelectionSearchWorkCounter::ArcRevisions => work.arc_revisions,
        CandidateSelectionSearchWorkCounter::SupportWordsExamined => work.support_words_examined,
        CandidateSelectionSearchWorkCounter::ArcQueueInsertions => work.arc_queue_insertions,
        CandidateSelectionSearchWorkCounter::RemovedValues => work.removed_values,
        CandidateSelectionSearchWorkCounter::EmptyDomainPrunes => work.empty_domain_prunes,
        CandidateSelectionSearchWorkCounter::CompletedAssignments => work.completed_assignments,
        CandidateSelectionSearchWorkCounter::Backtracks => work.backtracks,
    }
}

#[test]
fn trail_depth_is_a_maximum_observation_not_a_sum() {
    let mut work = CandidateSelectionSearchWork::default();
    work.observe_maximum_trail_depth(4);
    work.observe_maximum_trail_depth(2);
    work.observe_maximum_trail_depth(7);
    assert_eq!(work.maximum_trail_depth, 7);
}

#[test]
fn backend_failure_evidence_has_typed_cause_wire_values() {
    let evidence = BackendEvidence::CandidateSelectionBackendFailureCause {
        backend: BackendSlot::new(2),
        phase: CandidateSelectionBackendFailurePhase::Search,
        cause: CandidateSelectionSearchCause::InvariantViolation {
            invariant: CandidateSelectionSearchInvariant::MissingCandidate {
                item: 3,
                ordinal: 5,
            },
        },
    };
    let json = serde_json::to_value(&evidence).expect("failure evidence serializes");
    assert_eq!(
        json["CandidateSelectionBackendFailureCause"]["phase"],
        "search"
    );
    assert_eq!(
        json["CandidateSelectionBackendFailureCause"]["cause"]["InvariantViolation"]["invariant"]["MissingCandidate"]
            ["item"],
        3_u64
    );
}

#[test]
fn width_limitation_carries_public_item_and_both_width_operands() {
    let issue = CapabilityIssue::candidate_selection_domain_width(
        BackendSlot::new(1),
        "item exceeds local width",
        Some(CapabilityFeature::ExactOneChoices),
        CandidateSelectionDomainWidth::new("item:a".into(), 65, 64),
    );
    assert!(matches!(
        issue.evidence.as_slice(),
        [BackendEvidence::CandidateSelectionDomainWidth { limit, .. }]
            if limit.observed_width == 65 && limit.maximum_width == 64
    ));
    let round_trip = serde_json::to_value(&issue).expect("width issue serializes");
    assert_eq!(
        round_trip["evidence"][0]["CandidateSelectionDomainWidth"]["limit"]["item"],
        "item:a"
    );
    assert_eq!(
        round_trip["evidence"][0]["CandidateSelectionDomainWidth"]["limit"]["maximum_width"],
        64_usize
    );
}
