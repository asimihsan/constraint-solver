// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Run-scoped online decision recorder and observer projection.

#![expect(
    clippy::multiple_inherent_impl,
    reason = "record and restore operations are split into focused modules"
)]

#[path = "online/iteration.rs"]
mod iteration;
#[cfg(test)]
#[path = "online/iteration_tests.rs"]
mod iteration_tests;
#[path = "online/observer.rs"]
mod observer;
#[path = "online/operator_visits.rs"]
mod operator_visits;
#[path = "online/pre_lns.rs"]
mod pre_lns;
#[path = "online/predecision.rs"]
mod predecision;
#[path = "online/records.rs"]
mod records;
#[path = "online/restore.rs"]
mod restore;

use std::collections::BTreeMap;

use super::model::{
    LnsAppliedStepDisposition, LnsAppliedStepEvent, LnsBestPromotionEvent,
    LnsProposalDecisionIdentity, LnsStepDecisionEvent, LnsStepDecisionIdentity,
    LnsStepDecisionOutcome, LnsStepSelectionReason,
};
use super::projection::step_identity;
use super::{
    DecisionRecordOrdinal, LNS_DECISION_STREAM_SCHEMA_VERSION, LnsDecisionEvent,
    LnsDecisionEvidenceCapacity, LnsDecisionEvidenceContext, LnsDecisionStream,
    LnsDecisionStreamError, SearchRunStartedTransition, SearchStateAuthority, SearchStateVisitId,
    SearchStateVisitIdentity, TerminalReturnedStateSource, TerminalReturnedStateTransition,
    TrialRollbackTransition,
};
use crate::VisitContinuityViolation;
use crate::{
    EvaluatedScore, LnsLifecycleEvent, LnsLifecycleObserver, LnsProposalOriginToken, LnsReport,
    StateFingerprint,
};

struct AppliedVisit {
    before: SearchStateVisitIdentity,
    result: SearchStateVisitIdentity,
    authority: SearchStateAuthority,
}

struct PendingRestore {
    before: SearchStateVisitIdentity,
    result: SearchStateVisitIdentity,
    kind: crate::SearchableRestoreKind,
    authority: SearchStateAuthority,
    source: Option<SearchStateVisitIdentity>,
    compensates_attempt_ordinal: Option<u64>,
}

struct PendingInstallation {
    trajectory: SearchStateVisitIdentity,
    before_live: SearchStateVisitIdentity,
    result: SearchStateVisitIdentity,
    speculative_steps: Vec<LnsStepDecisionIdentity>,
}

struct PendingPromotion {
    step: LnsStepDecisionIdentity,
    proposal: LnsProposalDecisionIdentity,
    previous_best: EvaluatedScore,
    promoted_best: EvaluatedScore,
}

struct PendingStep {
    identity: LnsStepDecisionIdentity,
    operator_action: Option<crate::LnsOperatorAction>,
    source: SearchStateVisitIdentity,
    accepted: Vec<LnsProposalDecisionIdentity>,
    selected: Option<LnsProposalDecisionIdentity>,
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "re-exported across the private decision-evidence module boundary"
)]
pub(crate) struct OnlineDecisionObserver<'observer, O> {
    delegate: &'observer mut O,
    recorder: OnlineDecisionRecorder,
    delivered_records: usize,
    predecision_bootstrap: Option<(
        crate::PredecisionRunStartAuthority,
        crate::PredecisionConfigurationSelection,
    )>,
}

impl<'observer, O> OnlineDecisionObserver<'observer, O>
where
    O: LnsLifecycleObserver,
{
    pub(crate) const fn new(
        delegate: &'observer mut O,
        context: LnsDecisionEvidenceContext,
        capacity: LnsDecisionEvidenceCapacity,
        evidence_policy: crate::LnsEvidencePolicyConfig,
    ) -> Self {
        Self {
            delegate,
            recorder: OnlineDecisionRecorder::new(context, capacity, evidence_policy),
            delivered_records: 0,
            predecision_bootstrap: None,
        }
    }

    pub(crate) fn install_predecision_bootstrap(
        &mut self,
        authority: crate::PredecisionRunStartAuthority,
        selection: crate::PredecisionConfigurationSelection,
    ) {
        assert!(
            self.predecision_bootstrap.is_none(),
            "predecision bootstrap may only be installed once"
        );
        self.predecision_bootstrap = Some((authority, selection));
    }

    fn dispatch_new_records(&mut self) {
        let start = self.delivered_records;
        for event in &self.recorder.events[start..] {
            self.delegate.on_canonical_decision_event(event);
        }
        self.delivered_records = self.recorder.events.len();
    }

    pub(crate) fn finish(self) -> Result<LnsDecisionStream, LnsDecisionStreamError> {
        self.recorder.finish()
    }
}

struct OnlineDecisionRecorder {
    context: LnsDecisionEvidenceContext,
    capacity: LnsDecisionEvidenceCapacity,
    evidence_policy: crate::LnsEvidencePolicyConfig,
    events: Vec<LnsDecisionEvent>,
    pending_refinement_nodes: Vec<crate::RefinementOutputNode>,
    pending_unchanged_refinement_outputs: Vec<crate::UnchangedRefinementOutput>,
    next_record: u64,
    next_visit: u64,
    next_selection_ordinal: u64,
    next_predecision_observer_ordinal: u64,
    /// The searchable state decisions are taken against, or `None` before the
    /// run has started. One field, so the live visit and an open trajectory
    /// cannot drift apart.
    source: Option<super::lifecycle_model::SearchSource>,
    reserved: BTreeMap<LnsProposalOriginToken, AppliedVisit>,
    committed: BTreeMap<LnsProposalOriginToken, AppliedVisit>,
    pending_step: Option<PendingStep>,
    observed_rollbacks: BTreeMap<LnsProposalOriginToken, SearchStateVisitIdentity>,
    origin_visits: BTreeMap<LnsProposalOriginToken, SearchStateVisitIdentity>,
    selected_archive_origin_visit: Option<SearchStateVisitIdentity>,
    pending_restore: Option<PendingRestore>,
    pending_installation: Option<PendingInstallation>,
    restore_attempt_ordinal: u64,
    last_failed_restore_attempt: Option<u64>,
    trajectory_visits: BTreeMap<(u64, u64), SearchStateVisitIdentity>,
    trajectory_promotions: BTreeMap<(u64, u64), PendingPromotion>,
    previous_best: Option<EvaluatedScore>,
    terminal_requested_restore: Option<crate::LnsLifecycleRestoreOutcome>,
    terminal_compensation: Option<crate::LnsLifecycleRestoreOutcome>,
    failure: Option<LnsDecisionStreamError>,
    closed: bool,
}

impl OnlineDecisionRecorder {
    const fn new(
        context: LnsDecisionEvidenceContext,
        capacity: LnsDecisionEvidenceCapacity,
        evidence_policy: crate::LnsEvidencePolicyConfig,
    ) -> Self {
        Self {
            context,
            capacity,
            evidence_policy,
            events: Vec::new(),
            pending_refinement_nodes: Vec::new(),
            pending_unchanged_refinement_outputs: Vec::new(),
            next_record: 0,
            next_visit: 1,
            next_selection_ordinal: 0,
            next_predecision_observer_ordinal: 0,
            source: None,
            reserved: BTreeMap::new(),
            committed: BTreeMap::new(),
            pending_step: None,
            observed_rollbacks: BTreeMap::new(),
            origin_visits: BTreeMap::new(),
            selected_archive_origin_visit: None,
            pending_restore: None,
            pending_installation: None,
            restore_attempt_ordinal: 0,
            last_failed_restore_attempt: None,
            trajectory_visits: BTreeMap::new(),
            trajectory_promotions: BTreeMap::new(),
            previous_best: None,
            terminal_requested_restore: None,
            terminal_compensation: None,
            failure: None,
            closed: false,
        }
    }

    fn start(&mut self, score: EvaluatedScore, fingerprint: Option<StateFingerprint>) {
        let visit = self.identity(SearchStateVisitId::RUN_START);
        self.source = Some(super::lifecycle_model::SearchSource::Live {
            visit: visit.clone(),
        });
        self.previous_best = Some(score.clone());
        self.append(LnsDecisionEvent::SearchRunStartedTransition(Box::new(
            SearchRunStartedTransition {
                record_ordinal: DecisionRecordOrdinal(0),
                visit,
                initial_score: score,
                initial_fingerprint: fingerprint,
            },
        )));
    }

    fn reserve_selected(
        &mut self,
        proposal: &LnsProposalOriginToken,
        authority: SearchStateAuthority,
    ) -> Option<SearchStateVisitIdentity> {
        assert!(
            self.failure.is_none(),
            "decision recorder cannot reserve after an invariant failure"
        );
        assert!(
            self.next_visit < self.capacity.max_visits,
            "admitted decision-evidence visit capacity must be infallible"
        );
        let source = self.source.as_ref()?;
        let before = match authority {
            SearchStateAuthority::LiveCurrent => source.live().clone(),
            SearchStateAuthority::TrajectoryLocal => {
                source.trajectory().unwrap_or_else(|| source.live()).clone()
            }
        };
        let result = self.identity(SearchStateVisitId(self.next_visit));
        self.next_visit += 1;
        self.reserved.insert(
            proposal.clone(),
            AppliedVisit {
                before,
                result: result.clone(),
                authority,
            },
        );
        Some(result)
    }

    fn commit_selected(&mut self, visit: &SearchStateVisitIdentity) {
        let pending_origin = self
            .reserved
            .iter()
            .find(|(_origin, pending)| pending.result == *visit)
            .map(|(origin, _pending)| origin.clone());
        let Some(origin) = pending_origin else {
            self.fail(LnsDecisionStreamError::continuity(
                VisitContinuityViolation::NoPendingProposalOrigin {
                    visit: visit.clone(),
                },
            ));
            return;
        };
        let Some(applied) = self.reserved.remove(&origin) else {
            self.fail(LnsDecisionStreamError::continuity(
                VisitContinuityViolation::ReservationMissing {
                    origin: Box::new(origin),
                },
            ));
            return;
        };
        let Some(source) = self.source.as_mut() else {
            self.fail(LnsDecisionStreamError::continuity(
                VisitContinuityViolation::Unanchored,
            ));
            return;
        };
        match applied.authority {
            SearchStateAuthority::LiveCurrent => source.advance_live(applied.result.clone()),
            SearchStateAuthority::TrajectoryLocal => source.open_trajectory(applied.result.clone()),
        }
        self.committed.insert(origin, applied);
    }

    fn close(&mut self, report: &LnsReport, fingerprint: Option<StateFingerprint>) {
        let Some(last) = self.source.as_ref().map(|source| source.live().clone()) else {
            self.fail(LnsDecisionStreamError::continuity(
                VisitContinuityViolation::Unanchored,
            ));
            return;
        };
        let source = self.terminal_source(report);
        self.append(LnsDecisionEvent::TerminalReturnedStateTransition(Box::new(
            TerminalReturnedStateTransition {
                record_ordinal: DecisionRecordOrdinal(0),
                last_searchable_visit: last,
                source,
                requested_restore_outcome: self.terminal_requested_restore,
                compensation_outcome: self.terminal_compensation,
                returned_score: report.returned_score.clone(),
                returned_fingerprint: fingerprint,
            },
        )));
        self.closed = true;
    }

    fn terminal_source(&self, report: &LnsReport) -> TerminalReturnedStateSource {
        if report.final_state.outcome == crate::LnsFinalStateOutcome::RestoredBestKnown {
            return TerminalReturnedStateSource::BestKnown;
        }
        if report.final_state.outcome == crate::LnsFinalStateOutcome::UnverifiedArchiveRecovery
            || super::lifecycle_model::terminal_restore_left_residue(
                self.terminal_requested_restore,
                self.terminal_compensation,
            )
        {
            return TerminalReturnedStateSource::FailedRestoreResidue;
        }
        if report.accepted_count > 0 {
            TerminalReturnedStateSource::LastAccepted
        } else if report
            .pre_lns_selections
            .iter()
            .any(|selection| matches!(selection, crate::PreLnsSelectionRecord::Selected { .. }))
        {
            TerminalReturnedStateSource::PreLnsSeed
        } else {
            TerminalReturnedStateSource::RunStart
        }
    }

    fn finish(self) -> Result<LnsDecisionStream, LnsDecisionStreamError> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        if !self.closed {
            return Err(LnsDecisionStreamError::MissingTerminalClosure);
        }
        let stream = LnsDecisionStream {
            schema_version: LNS_DECISION_STREAM_SCHEMA_VERSION,
            run_id: self.context.run_id,
            effective_config_id: self.context.effective_config_id,
            objective_observation: self.context.objective_observation,
            evidence_policy: self.evidence_policy,
            events: self.events,
        };
        stream.validate()?;
        Ok(stream)
    }

    /// The source a decision in `execution` is taken against.
    ///
    /// Delegates to [`SearchSource::for_execution`], which is the ONE statement
    /// of the authority rule. This used to be a context-free `active_visit`
    /// that always preferred the trajectory, disagreeing with the validator for
    /// every ordinary step taken while a trajectory was open.
    pub(super) fn source_for(
        &self,
        execution: crate::LnsDecisionExecutionContext,
    ) -> Option<SearchStateVisitIdentity> {
        self.source
            .as_ref()
            .map(|source| source.for_execution(execution).clone())
    }

    /// The state being searched right now -- trajectory when open, else live.
    pub(super) fn currently_searched_visit(&self) -> Option<SearchStateVisitIdentity> {
        self.source
            .as_ref()
            .map(|source| source.currently_searched().clone())
    }

    /// The live visit, whether or not a trajectory is open.
    pub(super) fn live_visit(&self) -> Option<SearchStateVisitIdentity> {
        self.source.as_ref().map(|source| source.live().clone())
    }

    pub(super) fn identity(&self, ordinal: SearchStateVisitId) -> SearchStateVisitIdentity {
        SearchStateVisitIdentity {
            run_id: self.context.run_id.clone(),
            ordinal,
        }
    }

    pub(super) fn append(&mut self, mut event: LnsDecisionEvent) {
        if self.failure.is_some() {
            return;
        }
        assert!(
            self.next_record < self.capacity.max_records,
            "admitted decision-evidence record capacity must be infallible"
        );
        super::builder::set_record_ordinal(&mut event, DecisionRecordOrdinal(self.next_record));
        self.next_record += 1;
        self.events.push(event);
    }

    pub(super) fn fail(&mut self, error: LnsDecisionStreamError) {
        if self.failure.is_none() {
            self.failure = Some(error);
        }
    }
}
