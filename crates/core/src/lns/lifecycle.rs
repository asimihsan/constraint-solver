// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Authoritative lifecycle transitions emitted by LNS orchestration.

use super::LnsExplorationPhaseKind;
use crate::{
    EvaluatedScore, LnsArchiveRestartKind, LnsFinalStatePolicy, LnsOperatorId, Neighborhood,
    RepairAssignmentFingerprint, RepairCandidateId, StateFingerprint,
};
use serde::{Deserialize, Serialize};

/// Exact exploration restore request identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LnsExplorationRestoreIdentity {
    /// Startup or restart phase.
    pub phase_kind: LnsExplorationPhaseKind,
    /// Solver-owned phase occurrence ordinal.
    pub phase_instance_ordinal: u64,
    /// Probe/trajectory being prepared, when applicable.
    pub trajectory_ordinal: Option<u64>,
    /// Requested destination fingerprint.
    pub requested_fingerprint: Option<StateFingerprint>,
    /// Requested destination score.
    pub requested_score: EvaluatedScore,
}

/// The intended source state for a restoration transition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LnsLifecycleRestoreSource {
    /// An archive entry selected for a searchable restart.
    Archive {
        /// Stable fingerprint of the selected entry.
        fingerprint: StateFingerprint,
        /// Iteration that accepted the archived entry.
        accepted_iteration: u64,
        /// Search role of the selected entry.
        restart_kind: LnsArchiveRestartKind,
    },
    /// The best-known terminal state requested by final-state policy.
    TerminalBestKnown {
        /// Governing final-state policy.
        policy: LnsFinalStatePolicy,
        /// Score the terminal restore must install.
        target_score: EvaluatedScore,
    },
}

/// Optional identity shared by lifecycle events.
///
/// Trial and commit events populate candidate identity. Restore events instead
/// identify their source and may omit neighborhood/candidate fields because no
/// assignment is being evaluated.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LnsLifecycleIdentity<Score = EvaluatedScore> {
    /// Exploration-specific requested restore identity, absent elsewhere.
    pub exploration_restore: Option<LnsExplorationRestoreIdentity>,
    /// LNS iteration when the transition occurred, when it is iteration-scoped.
    pub iteration: Option<u64>,
    /// Selected neighborhood, when the transition is neighborhood-scoped.
    pub neighborhood: Option<Neighborhood>,
    /// Selected operator action, when the neighborhood has one.
    pub operator_id: Option<LnsOperatorId>,
    /// Evaluated repair candidate, when one exists.
    pub candidate_id: Option<RepairCandidateId>,
    /// Stable assignment identity, when one exists.
    pub assignment_fingerprint: Option<RepairAssignmentFingerprint>,
    /// Domain fingerprint before the transition, when supplied by the domain.
    pub pre_fingerprint: Option<StateFingerprint>,
    /// Domain fingerprint after the transition, when supplied by the domain.
    pub post_fingerprint: Option<StateFingerprint>,
    /// Authoritative score before the transition.
    pub pre_score: Score,
    /// Authoritative score after the transition.
    pub post_score: Score,
}

/// Score evidence for one boundary of a restore.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LnsRestoreScore {
    /// The score authority supplied an observation at this boundary.
    /// The restore outcome says whether the resulting state was verified.
    Observed(EvaluatedScore),
    /// The objective authority could not establish a trusted score.
    Unavailable(Box<crate::ObjectiveRestoreCaptureError>),
}

impl From<EvaluatedScore> for LnsRestoreScore {
    fn from(score: EvaluatedScore) -> Self {
        Self::Observed(score)
    }
}

/// Explicit outcome of a state restoration attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsLifecycleRestoreOutcome {
    /// Restoration was not attempted because no state was eligible.
    NotAttempted,
    /// No eligible archived state existed for restoration.
    NoEligibleEntry,
    /// The requested snapshot was restored and is now installed.
    Restored,
    /// The domain does not support this restoration.
    Unsupported,
    /// The domain rejected this restoration.
    Rejected,
    /// A restore installed a state whose score did not match the requested score.
    ScoreMismatch,
    /// A restore installed a state whose fingerprint did not match the requested snapshot.
    FingerprintMismatch,
    /// A compensating restore returned the latest accepted state.
    CompensatedLatestAccepted,
    /// A compensating restore returned the state present before the failed restore.
    CompensatedPreviousState,
}

/// One authoritative LNS state transition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LnsLifecycleEvent {
    /// An evaluated trial was rolled back before any acceptance decision committed it.
    TrialRolledBack(LnsLifecycleIdentity),
    /// An accepted candidate was re-applied and committed as the current search state.
    AcceptedCommitted(LnsLifecycleIdentity),
    /// Exploration restored its phase root before evaluating or committing another probe.
    ExplorationRootRestore {
        /// Identity before and after the restore.
        identity: LnsLifecycleIdentity<LnsRestoreScore>,
        /// Whether restoration succeeded or required compensation.
        outcome: LnsLifecycleRestoreOutcome,
    },
    /// Archive/restart restored a state that subsequent search may use as its current state.
    SearchableArchiveRestore {
        /// Selected archive source, retained even when restoration fails.
        source: LnsLifecycleRestoreSource,
        /// Identity before and after the restore.
        identity: LnsLifecycleIdentity<LnsRestoreScore>,
        /// Whether restoration succeeded or required compensation.
        outcome: LnsLifecycleRestoreOutcome,
    },
    /// Final-state policy performed a terminal restore after search ended.
    TerminalFinalRestore {
        /// Requested terminal source, retained even when restoration fails.
        source: LnsLifecycleRestoreSource,
        /// Identity before and after the restore.
        identity: LnsLifecycleIdentity<LnsRestoreScore>,
        /// Whether restoration succeeded or required compensation.
        outcome: LnsLifecycleRestoreOutcome,
    },
}

/// Receives authoritative LNS lifecycle events.
///
/// Observers are read-only. Their presence must not affect selection,
/// acceptance, archive retention, final state, or random-number consumption.
pub trait LnsLifecycleObserver {
    /// Whether this observer requires lifecycle records.
    ///
    /// The source-compatible `run_lns` wrapper installs an inert observer so
    /// it does not trigger optional domain inspection hooks.
    fn wants_lifecycle_events(&self) -> bool {
        true
    }

    /// Receives one lifecycle transition in orchestration order.
    fn on_lifecycle_event(&mut self, event: &LnsLifecycleEvent);

    /// Receives an identity-bearing canonical record after it has been
    /// appended to the evidence stream.
    ///
    /// This callback is used only by the decision-evidence front door. Its
    /// borrowed value is the same authoritative record retained by
    /// [`crate::LnsReport::decision_stream`]; observers must not reconstruct
    /// searchable visits from the legacy lifecycle callback.
    fn on_canonical_decision_event(&mut self, _event: &crate::LnsDecisionEvent) {}

    /// Returns the exact searchable state used by the next ordinary
    /// predecision provider request.
    #[doc(hidden)]
    fn active_search_state_visit(&self) -> Option<crate::SearchStateVisitIdentity> {
        None
    }

    /// Appends an operator domain before policy choice or RNG consumption.
    #[doc(hidden)]
    fn on_predecision_operator_domain(
        &mut self,
        _state: &crate::PredecisionStateRef,
        _domain: &crate::PredecisionOperatorDomain,
    ) {
    }

    /// Appends the selected-action neighborhood domain before child invocation.
    #[doc(hidden)]
    fn on_predecision_neighborhood_domain(
        &mut self,
        _state: &crate::PredecisionStateRef,
        _occurrence: &crate::OperatorSelectionVisitOccurrence,
        _selected_action: &crate::LnsOperatorAction,
        _domain: &crate::PredecisionFactoredDomain,
    ) {
    }

    /// Appends the repair domain after subproblem construction and before the
    /// backend call.
    #[doc(hidden)]
    fn on_predecision_repair_domain(
        &mut self,
        _state: &crate::PredecisionStateRef,
        _selected_action: &crate::LnsOperatorAction,
        _request_digest: &[u8; 32],
        _domain: &crate::PredecisionFactoredDomain,
    ) {
    }

    /// Appends the final bounded proposal pool before the first trial.
    #[doc(hidden)]
    fn on_predecision_proposal_pool(
        &mut self,
        _state: &crate::PredecisionStateRef,
        _selected_action: &crate::LnsOperatorAction,
        _pool: &crate::PredecisionProposalPool,
    ) {
    }

    /// Internal run-start seam used by the canonical evidence recorder.
    #[doc(hidden)]
    fn on_search_run_started(
        &mut self,
        _score: &EvaluatedScore,
        _fingerprint: Option<&StateFingerprint>,
    ) {
    }

    /// Records one exact evidence-only selector transcript and returns visit
    /// identities for its selected attempts in selected-neighborhood order.
    #[doc(hidden)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the exact selection-step identity remains explicit"
    )]
    fn on_operator_selection_transcript(
        &mut self,
        _outer_iteration: u64,
        _execution: crate::LnsDecisionExecutionContext,
        _phase_instance_ordinal: Option<u64>,
        _trajectory_ordinal: Option<u64>,
        _step_decision_ordinal: u64,
        _transcript: &crate::OperatorSelectionTranscript,
    ) -> Vec<crate::PendingNeighborhoodOperatorVisit> {
        Vec::new()
    }

    /// Appends one completed pre-LNS visit and its joined selection outcome.
    #[doc(hidden)]
    fn on_pre_lns_visit_finalized(
        &mut self,
        _visit: &crate::OperatorVisitEvent,
        _selection: &crate::PreLnsSelectionRecord,
        _resulting_score: &EvaluatedScore,
        _resulting_fingerprint: Option<&StateFingerprint>,
    ) {
    }

    /// Finalizes the selected neighborhood visit once repair output is known.
    #[doc(hidden)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the internal lifecycle seam carries the exact producing-step identity explicitly"
    )]
    fn on_neighborhood_operator_visit_finalized(
        &mut self,
        _outer_iteration: u64,
        _execution: crate::LnsDecisionExecutionContext,
        _phase_instance_ordinal: Option<u64>,
        _trajectory_ordinal: Option<u64>,
        _step_decision_ordinal: u64,
        _visit: Option<&crate::PendingNeighborhoodOperatorVisit>,
        _outcome: crate::OperatorVisitOutcome,
    ) -> Option<crate::OperatorVisitId> {
        None
    }

    /// Publishes one fully buffered successful proposal-refinement layer.
    #[doc(hidden)]
    fn on_proposal_refinement_visits_finalized(
        &mut self,
        _visits: &[crate::ProposalRefinementVisit],
    ) {
    }

    /// Returns the exact searchable state against which refinement executes.
    ///
    /// Exploration neighborhood receipts are selected at the phase root, while
    /// refinement executes against a trajectory-local state. Evidence-aware
    /// observers therefore supply the current state authority independently of
    /// the neighborhood receipt's selection source.
    #[doc(hidden)]
    fn active_refinement_source_visit(&self) -> Option<crate::SearchStateVisitIdentity> {
        None
    }

    /// Publishes final retained refinement paths and convergence aliases.
    #[doc(hidden)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the internal lineage seam carries each exact authority explicitly"
    )]
    fn on_proposal_refinement_lineage_finalized(
        &mut self,
        _root_producing_operator_visit: &crate::OperatorVisitId,
        _root_input_count: u64,
        _retained: &[crate::RetainedRefinementLineage],
        _aliases: &[crate::ConvergentRefinementAlias],
        _discarded_paths: &[crate::RefinementCandidatePath],
        _layer_transitions: &[crate::RefinementLayerTransition],
    ) {
    }

    /// Finalizes a selected sweep receipt that deterministic probe sampling dropped.
    #[doc(hidden)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the internal lifecycle seam carries the exact exhausted-step identity explicitly"
    )]
    fn on_neighborhood_operator_visit_work_exhausted(
        &mut self,
        _outer_iteration: u64,
        _execution: crate::LnsDecisionExecutionContext,
        _phase_instance_ordinal: Option<u64>,
        _step_decision_ordinal: u64,
        _visit: &crate::PendingNeighborhoodOperatorVisit,
        _code: crate::OperatorVisitWorkExhaustedCode,
    ) {
    }

    /// Reserves a searchable visit before a selected proposal mutates state.
    #[doc(hidden)]
    fn reserve_selected_search_visit(
        &mut self,
        _proposal: &crate::LnsProposalOriginToken,
        _authority: crate::SearchStateAuthority,
    ) -> Option<crate::SearchStateVisitIdentity> {
        None
    }

    /// Commits a previously reserved visit after selected apply validation.
    #[doc(hidden)]
    fn commit_selected_search_visit(&mut self, _visit: &crate::SearchStateVisitIdentity) {}

    /// Reserves a visit before a searchable restore mutates state.
    #[doc(hidden)]
    fn reserve_searchable_restore(
        &mut self,
        _kind: crate::SearchableRestoreKind,
        _authority: crate::SearchStateAuthority,
    ) -> Option<crate::SearchStateVisitIdentity> {
        None
    }

    /// Records a restore outcome and commits its reserved visit only on success.
    #[doc(hidden)]
    fn complete_searchable_restore(
        &mut self,
        _reserved: Option<&crate::SearchStateVisitIdentity>,
        _outcome: crate::LnsLifecycleRestoreOutcome,
    ) {
    }

    /// Reserves a new live visit before installing a winning trajectory.
    #[doc(hidden)]
    fn reserve_trajectory_installation(
        &mut self,
        _phase_instance_ordinal: u64,
        _trajectory_ordinal: u64,
        _selected_origins: &[crate::LnsProposalOriginToken],
    ) -> Option<crate::SearchStateVisitIdentity> {
        None
    }

    /// Commits the winning trajectory installation after validation.
    #[doc(hidden)]
    fn complete_trajectory_installation(
        &mut self,
        _reserved: Option<&crate::SearchStateVisitIdentity>,
        _phase_instance_ordinal: u64,
        _trajectory_ordinal: u64,
        _outcome: LnsLifecycleRestoreOutcome,
    ) {
    }

    /// Appends a decision that terminates before proposal evaluation.
    #[doc(hidden)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the exact preproposal identity remains explicit"
    )]
    fn on_preproposal_decision(
        &mut self,
        _outer_iteration: u64,
        _execution: crate::LnsDecisionExecutionContext,
        _phase_instance_ordinal: Option<u64>,
        _trajectory_ordinal: Option<u64>,
        _step_decision_ordinal: u64,
        _outcome: crate::LnsStepDecisionOutcome,
    ) {
    }

    /// Starts a repaired step before any proposal trial mutates domain state.
    #[doc(hidden)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the exact repaired-step identity remains explicit"
    )]
    fn on_repaired_step_started(
        &mut self,
        _outer_iteration: u64,
        _execution: crate::LnsDecisionExecutionContext,
        _phase_instance_ordinal: Option<u64>,
        _trajectory_ordinal: Option<u64>,
        _step_decision_ordinal: u64,
        _neighborhood: &Neighborhood,
        _operator_action: Option<&crate::LnsOperatorAction>,
        _outcome: crate::LnsStepDecisionOutcome,
    ) {
    }

    /// Retains proof observed at the actual trial-rollback boundary.
    #[doc(hidden)]
    fn on_trial_rollback_observed(&mut self, _proposal: &crate::LnsProposalOriginToken) {}

    /// Finalizes ordered proposal decisions with the same authoritative best snapshot used by
    /// memory and acceptance, before any selected proposal is committed.
    #[doc(hidden)]
    fn on_proposal_decisions_finalized(
        &mut self,
        _current_score: &EvaluatedScore,
        _authoritative_best_score: &EvaluatedScore,
        _evaluations: &[crate::RepairCandidateEvaluation],
    ) {
    }

    /// Appends the selected transition immediately after its searchable visit commits.
    #[doc(hidden)]
    fn on_selected_application_committed(
        &mut self,
        _evaluation: &crate::RepairCandidateEvaluation,
        _current_score_before: &EvaluatedScore,
        _current_score_after: &EvaluatedScore,
        _best_improved: bool,
    ) {
    }

    /// Appends an archive decision at its orchestration boundary.
    #[doc(hidden)]
    fn on_archive_decision(&mut self, _event: &crate::LnsArchiveEvent) {}

    /// Retains a terminal requested-restore or compensation outcome for closure.
    #[doc(hidden)]
    fn on_terminal_restore_outcome(
        &mut self,
        _outcome: LnsLifecycleRestoreOutcome,
        _compensation: bool,
    ) {
    }

    /// Internal terminal closure seam after returned-state resolution.
    #[doc(hidden)]
    fn on_search_run_finished(
        &mut self,
        _report: &crate::LnsReport,
        _fingerprint: Option<&StateFingerprint>,
    ) {
    }
}

/// Internal observer used by the source-compatible [`super::run_lns`] wrapper.
pub(super) struct NoopLnsLifecycleObserver;

impl LnsLifecycleObserver for NoopLnsLifecycleObserver {
    fn wants_lifecycle_events(&self) -> bool {
        false
    }

    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}
