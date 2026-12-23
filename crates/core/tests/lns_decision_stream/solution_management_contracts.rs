// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact solution-management proposal joins.

use constraint_solver_core::{
    LnsArchiveEventKind, LnsArchiveOptions, LnsDecisionEvidenceContext,
    run_lns_with_decision_evidence,
};

use super::{RecordingObserver, fixture};

#[test]
fn best_promotion_and_archive_actions_name_the_exact_originating_proposal() {
    let (mut problem, mut selector, backend, options) = fixture();
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options.with_archive(LnsArchiveOptions::elite(4)),
        LnsDecisionEvidenceContext::new("run:solution-management", "config:archive")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    let stream = report.decision_stream.expect("stream");

    assert_eq!(stream.best_promotions().count(), 1);
    assert_eq!(
        stream
            .best_promotions()
            .next()
            .expect("promotion")
            .causing_proposal
            .candidate_id
            .as_str(),
        "candidate:selected"
    );
    let inserted = stream
        .archive_actions()
        .find(|event| event.action.kind == LnsArchiveEventKind::Inserted)
        .expect("archive insertion");
    let entry = inserted
        .entry_originating_proposal
        .as_ref()
        .map(|identity| identity.candidate_id.as_str());
    let cause = inserted
        .causing_proposal
        .as_ref()
        .map(|identity| identity.candidate_id.as_str());
    assert_eq!(entry, Some("candidate:selected"));
    assert_eq!(cause, Some("candidate:selected"));
    assert_eq!(
        inserted.entry_originating_proposal,
        inserted.causing_proposal
    );
}
