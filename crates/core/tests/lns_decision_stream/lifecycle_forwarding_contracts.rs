// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Composition contracts between canonical decision evidence and legacy lifecycle observers.

use super::*;

#[test]
fn evidence_frontdoor_forwards_legacy_lifecycle_events_in_order() {
    let (mut problem, mut selector, backend, options) = fixture();
    let mut observer = RecordingObserver::default();
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new("run:lifecycle-forwarding", "config:fixture")
            .expect("valid context"),
        &mut observer,
    )
    .expect("run");
    report
        .decision_stream
        .expect("decision stream")
        .validate()
        .expect("canonical stream remains valid");
    let trial = observer
        .events()
        .iter()
        .position(|event| matches!(event, LnsLifecycleEvent::TrialRolledBack(_)))
        .expect("trial rollback is forwarded");
    let committed = observer
        .events()
        .iter()
        .position(|event| matches!(event, LnsLifecycleEvent::AcceptedCommitted(_)))
        .expect("accepted commit is forwarded");
    assert!(trial < committed, "original lifecycle order is preserved");
}
