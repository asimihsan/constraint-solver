// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Online restore and trajectory-installation transitions.

use super::{
    DecisionRecordOrdinal, LnsBestPromotionEvent, LnsDecisionEvent, LnsDecisionStreamError,
    LnsProposalDecisionIdentity, LnsProposalOriginToken, OnlineDecisionRecorder,
    PendingInstallation, PendingRestore, SearchStateAuthority, SearchStateVisitId,
    SearchStateVisitIdentity,
};
use crate::VisitContinuityViolation;
use crate::lns::decision_evidence::{
    TrajectoryInstallationTransition, model::LnsTrajectoryCommitEvent,
};

impl OnlineDecisionRecorder {
    pub(super) fn reserve_restore(
        &mut self,
        kind: crate::SearchableRestoreKind,
        authority: SearchStateAuthority,
    ) -> Option<SearchStateVisitIdentity> {
        assert!(self.failure.is_none(), "restore after recorder failure");
        assert!(self.pending_restore.is_none(), "nested restore reservation");
        assert!(
            self.next_visit < self.capacity.max_visits,
            "admitted decision-evidence visit capacity must be infallible"
        );
        let state = self.source.as_ref()?;
        let before = match authority {
            SearchStateAuthority::LiveCurrent => state.live().clone(),
            SearchStateAuthority::TrajectoryLocal => {
                state.trajectory().unwrap_or_else(|| state.live()).clone()
            }
        };
        let result = self.identity(SearchStateVisitId(self.next_visit));
        let source = match kind {
            crate::SearchableRestoreKind::Archive => self.selected_archive_origin_visit.clone(),
            crate::SearchableRestoreKind::ExplorationRoot
            | crate::SearchableRestoreKind::TrajectoryInstallation
            | crate::SearchableRestoreKind::Compensation => None,
        };
        let compensates_attempt_ordinal = (kind == crate::SearchableRestoreKind::Compensation)
            .then_some(self.last_failed_restore_attempt)
            .flatten();
        self.pending_restore = Some(PendingRestore {
            before,
            result: result.clone(),
            kind,
            authority,
            source,
            compensates_attempt_ordinal,
        });
        Some(result)
    }

    pub(super) fn complete_restore(
        &mut self,
        reserved: Option<&SearchStateVisitIdentity>,
        outcome: crate::LnsLifecycleRestoreOutcome,
    ) {
        let Some(pending) = self.pending_restore.take() else {
            return;
        };
        if reserved != Some(&pending.result) {
            self.fail(LnsDecisionStreamError::continuity(
                VisitContinuityViolation::ReservedVisitDiffers {
                    observed: reserved.cloned(),
                    reserved: pending.result,
                },
            ));
            return;
        }
        let recorded_outcome = crate::SearchableRestoreOutcome::from(outcome);
        let disposition = recorded_outcome.disposition();
        let established = disposition == crate::RestoreDisposition::Established;
        let result_visit = established.then(|| pending.result.clone());
        self.append(LnsDecisionEvent::SearchableRestoreTransition(Box::new(
            crate::SearchableRestoreTransition {
                record_ordinal: DecisionRecordOrdinal(0),
                attempt_ordinal: self.restore_attempt_ordinal,
                kind: pending.kind,
                authority: pending.authority,
                before_visit: pending.before,
                source_visit: pending.source,
                compensates_attempt_ordinal: pending.compensates_attempt_ordinal,
                outcome: recorded_outcome,
                result_visit,
            },
        )));
        self.restore_attempt_ordinal += 1;
        if established {
            self.next_visit += 1;
            let Some(state) = self.source.as_mut() else {
                self.fail(LnsDecisionStreamError::continuity(
                    VisitContinuityViolation::Unanchored,
                ));
                return;
            };
            state.restore_established(pending.authority, pending.result);
            if pending.kind == crate::SearchableRestoreKind::Compensation {
                self.last_failed_restore_attempt = None;
            }
        }
        // Keyed off DISTURBANCE, not off "not established": a skipped attempt
        // touched nothing, so demanding a compensation for it rejects the next
        // legitimate restore.
        if disposition == crate::RestoreDisposition::Disturbed
            && pending.kind != crate::SearchableRestoreKind::Compensation
        {
            self.last_failed_restore_attempt = Some(self.restore_attempt_ordinal - 1);
        }
    }

    pub(super) fn reserve_installation(
        &mut self,
        phase: u64,
        trajectory: u64,
        selected_origins: &[LnsProposalOriginToken],
    ) -> Option<SearchStateVisitIdentity> {
        assert!(
            self.failure.is_none(),
            "installation after recorder failure"
        );
        assert!(
            self.pending_installation.is_none(),
            "nested trajectory-installation reservation"
        );
        assert!(
            self.next_visit < self.capacity.max_visits,
            "admitted decision-evidence visit capacity must be infallible"
        );
        let result = self.identity(SearchStateVisitId(self.next_visit));
        self.pending_installation = Some(PendingInstallation {
            trajectory: self.trajectory_visits.get(&(phase, trajectory)).cloned()?,
            before_live: self.live_visit()?,
            result: result.clone(),
            speculative_steps: selected_origins
                .iter()
                .map(|origin| {
                    LnsProposalDecisionIdentity::from_origin(self.context.run_id.clone(), origin)
                        .step
                })
                .collect(),
        });
        Some(result)
    }

    pub(super) fn complete_installation(
        &mut self,
        reserved: Option<&SearchStateVisitIdentity>,
        phase: u64,
        trajectory: u64,
        outcome: crate::LnsLifecycleRestoreOutcome,
    ) {
        let Some(pending) = self.pending_installation.take() else {
            return;
        };
        if reserved != Some(&pending.result) {
            self.fail(LnsDecisionStreamError::continuity(
                VisitContinuityViolation::ReservedVisitDiffers {
                    observed: reserved.cloned(),
                    reserved: pending.result,
                },
            ));
            return;
        }
        if outcome != crate::LnsLifecycleRestoreOutcome::Restored {
            self.append(LnsDecisionEvent::SearchableRestoreTransition(Box::new(
                crate::SearchableRestoreTransition {
                    record_ordinal: DecisionRecordOrdinal(0),
                    attempt_ordinal: self.restore_attempt_ordinal,
                    kind: crate::SearchableRestoreKind::TrajectoryInstallation,
                    authority: SearchStateAuthority::LiveCurrent,
                    before_visit: pending.before_live,
                    source_visit: Some(pending.trajectory),
                    compensates_attempt_ordinal: None,
                    outcome: crate::SearchableRestoreOutcome::from(outcome),
                    result_visit: None,
                },
            )));
            self.last_failed_restore_attempt = Some(self.restore_attempt_ordinal);
            self.restore_attempt_ordinal += 1;
            return;
        }
        let key = (phase, trajectory);
        self.trajectory_visits.remove(&key);
        self.append(LnsDecisionEvent::TrajectoryCommit(Box::new(
            LnsTrajectoryCommitEvent {
                record_ordinal: DecisionRecordOrdinal(0),
                trajectory_terminal_source_visit: pending.trajectory.clone(),
                phase_instance_ordinal: phase,
                speculative_steps: pending.speculative_steps,
            },
        )));
        self.append(LnsDecisionEvent::TrajectoryInstallationTransition(
            Box::new(TrajectoryInstallationTransition {
                record_ordinal: DecisionRecordOrdinal(0),
                trajectory_terminal_source_visit: pending.trajectory,
                before_live_visit: pending.before_live,
                result_visit: pending.result.clone(),
                phase_instance_ordinal: phase,
                trajectory_ordinal: trajectory,
            }),
        ));
        self.next_visit += 1;
        if let Some(state) = self.source.as_mut() {
            state.close_trajectory(Some(pending.result.clone()));
        }
        if let Some(promotion) = self.trajectory_promotions.remove(&key) {
            self.append(LnsDecisionEvent::BestPromotion(Box::new(
                LnsBestPromotionEvent {
                    record_ordinal: DecisionRecordOrdinal(0),
                    causing_visit: pending.result,
                    step: promotion.step,
                    causing_proposal: promotion.proposal,
                    previous_best: promotion.previous_best,
                    promoted_best: promotion.promoted_best,
                },
            )));
        }
    }
}
