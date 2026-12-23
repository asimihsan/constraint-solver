// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Archive restart and late-acceptance synchronization contracts.

use super::*;

#[test]
fn archive_restart_escapes_local_basin_and_finds_better_state() {
    let archived = basin_run(archive_options(
        LnsArchiveSelectionPolicy::BestScoreThenOldest,
    ));
    let disabled = basin_run(LnsArchiveOptions::disabled());

    assert_eq!(archived.best_score.score.values()[2], 0);
    assert_eq!(archived.returned_score.score.values()[2], 0);
    assert_eq!(disabled.best_score.score.values()[2], 5);
    assert_eq!(disabled.returned_score.score.values()[2], 7);
    assert_eq!(archived.archive.status, LnsArchiveStatus::Enabled);
    assert_eq!(archived.archive.entries.len(), 3);
    assert!(
        archived.iterations[1].archive_events.iter().any(|event| {
            event.kind == LnsArchiveEventKind::RestoreCompleted
                && event.restore_outcome == Some(LnsArchiveRestoreOutcome::Restored)
        }),
        "the non-improving accepted state should trigger a complete-state restore"
    );
    assert!(
        archived.iterations[0]
            .archive_events
            .iter()
            .any(|event| { event.retention == Some(LnsArchiveRetentionMode::DiversityPreserved) }),
        "diversity keys should be reported when the domain supplies them"
    );
}

#[test]
fn terminal_archive_restore_returns_the_archived_proposal_origin() {
    let report = basin_run_with_budget(
        archive_options(LnsArchiveSelectionPolicy::BestScoreThenOldest),
        2,
    );
    let restored = report
        .iterations
        .last()
        .expect("budget-two run reports its restoring iteration")
        .archive_events
        .iter()
        .find(|event| {
            event.kind == LnsArchiveEventKind::RestoreCompleted
                && event.restore_outcome == Some(LnsArchiveRestoreOutcome::Restored)
        })
        .expect("terminal iteration restores one archived state");
    let archived_origin = restored
        .entry_originating_proposal
        .as_ref()
        .expect("restored archive entry retains its producing proposal");

    assert_eq!(
        report.returned_state_origin,
        LnsReturnedStateOrigin::Proposal {
            occurrence: LnsProposalOccurrenceIdentity::from(archived_origin),
        }
    );
}

#[test]
fn steady_state_archive_restore_rebases_late_current_and_retains_cursor() {
    let report = basin_run_with_budget(
        archive_options(LnsArchiveSelectionPolicy::BestScoreThenOldest),
        4,
    );
    let restored_step = &report.iterations[2];
    let after_restored_step = &report.iterations[3];
    let acceptance = restored_step
        .acceptance
        .as_ref()
        .expect("post-restore repair has acceptance evidence");
    assert_eq!(acceptance.current.score.values(), &[0, 0, 5]);
    assert_eq!(
        acceptance.parameters,
        constraint_solver_core::AcceptancePolicyParameters::Late {
            history_len: 2,
            threshold_index: 0,
        }
    );
    assert_eq!(
        after_restored_step
            .acceptance
            .as_ref()
            .expect("next decision has acceptance evidence")
            .parameters,
        constraint_solver_core::AcceptancePolicyParameters::Late {
            history_len: 2,
            threshold_index: 1,
        },
        "the post-restore accepted observation must advance the retained cursor once"
    );
}
