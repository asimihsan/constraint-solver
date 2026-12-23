// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Internal LNS iteration outcome helpers.

use crate::{
    EvaluatedScore, LnsProposalOccurrenceIdentity, LnsProposalOriginToken,
    MultiLevelAcceptanceReport, MultiLevelScore, RepairCandidateId, RepairEvidence,
    ScoreArithmeticError, StopReason, repair::RepairCapabilities,
};

use super::{
    LnsBuiltRepairStatus, LnsDecisionExecutionContext, LnsIterationReport, LnsMemoryReport,
    LnsRepairStatus, Neighborhood, NeighborhoodOutcomeKind, RepairCandidateEvaluation, ScoreDelta,
    report::LNS_ITERATION_REPORT_SCHEMA_VERSION,
};

/// Immutable context shared by one LNS iteration.
pub(in crate::lns) struct IterationContext {
    /// Iteration number.
    pub iteration: u64,
    /// Selected neighborhood.
    pub neighborhood: Neighborhood,
    /// Backend name.
    pub backend: String,
    /// Backend capabilities observed before repair.
    pub backend_capabilities: RepairCapabilities,
    /// Score before repair.
    pub pre_repair_score: EvaluatedScore,
    /// Finalized selector-owned inclusive repair-pool maximum.
    pub finalized_repair_pool_maximum: Option<crate::RepairPoolOptions>,
    pub execution: LnsDecisionExecutionContext,
    pub phase_instance_ordinal: Option<u64>,
    pub trajectory_ordinal: Option<u64>,
    pub step_decision_ordinal: u64,
    pub pending_operator_visit: Option<crate::PendingNeighborhoodOperatorVisit>,
    pub producing_operator_visit: Option<crate::OperatorVisitId>,
}

/// Iteration context after the domain constructed a validated repair subproblem.
///
/// The wrapper is the forcing function: every constructed-phase outcome owns
/// the exact scope, while a build failure cannot manufacture one. “Built” here
/// means construction completed; it does not assert that a backend call
/// succeeded.
pub(in crate::lns) struct BuiltIterationContext {
    context: IterationContext,
    scope: crate::RepairScopeReport,
}

impl BuiltIterationContext {
    pub(in crate::lns) fn new(
        context: IterationContext,
        subproblem: &crate::RepairSubproblem,
    ) -> Self {
        Self {
            context,
            scope: crate::RepairScopeReport::from_subproblem(subproblem),
        }
    }

    fn into_parts(self) -> (IterationContext, crate::RepairScopeReport) {
        (self.context, self.scope)
    }

    pub(in crate::lns) fn status(&self, outcome: LnsBuiltRepairStatus) -> LnsRepairStatus {
        LnsRepairStatus::Built {
            scope: self.scope.clone(),
            outcome,
        }
    }
}

impl std::ops::Deref for BuiltIterationContext {
    type Target = IterationContext;

    fn deref(&self) -> &Self::Target {
        &self.context
    }
}

impl std::ops::DerefMut for BuiltIterationContext {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.context
    }
}

impl IterationContext {
    /// Creates iteration context.
    pub(in crate::lns) const fn new(
        iteration: u64,
        neighborhood: Neighborhood,
        backend: String,
        pre_repair_score: EvaluatedScore,
        backend_capabilities: RepairCapabilities,
    ) -> Self {
        Self {
            iteration,
            neighborhood,
            backend,
            backend_capabilities,
            pre_repair_score,
            finalized_repair_pool_maximum: None,
            execution: LnsDecisionExecutionContext::Ordinary,
            phase_instance_ordinal: None,
            trajectory_ordinal: None,
            step_decision_ordinal: 0,
            pending_operator_visit: None,
            producing_operator_visit: None,
        }
    }

    pub(in crate::lns) fn with_pending_operator_visit(
        mut self,
        visit: Option<crate::PendingNeighborhoodOperatorVisit>,
    ) -> Self {
        self.pending_operator_visit = visit;
        self
    }

    /// Attaches finalized selector-owned repair-pool authority.
    pub(in crate::lns) const fn with_finalized_repair_pool_maximum(
        mut self,
        maximum: Option<crate::RepairPoolOptions>,
    ) -> Self {
        self.finalized_repair_pool_maximum = maximum;
        self
    }

    pub(in crate::lns) const fn with_exploration_identity(
        mut self,
        execution: LnsDecisionExecutionContext,
        phase: u64,
        trajectory: u64,
        step: u64,
    ) -> Self {
        self.execution = execution;
        self.phase_instance_ordinal = Some(phase);
        self.trajectory_ordinal = Some(trajectory);
        self.step_decision_ordinal = step;
        self
    }
}

/// One completed iteration and its producer-owned proposal outcome.
pub(in crate::lns) struct IterationOutcome {
    report: LnsIterationReport,
    proposals: IterationProposals,
    feedback_outcome: NeighborhoodOutcomeKind,
    stop_reason: Option<StopReason>,
}

enum IterationProposals {
    NoProposal,
    Uncommitted,
    Committed(LnsProposalOccurrenceIdentity),
}

impl IterationOutcome {
    pub(in crate::lns) fn explain_failure(
        &mut self,
        problem: &impl super::orchestrator::LnsProblem,
    ) {
        super::failure_feedback::attach_failure_explanation(problem, &mut self.report);
    }

    pub(in crate::lns) const fn report(&self) -> &LnsIterationReport {
        &self.report
    }

    pub(in crate::lns) const fn feedback_outcome(&self) -> &NeighborhoodOutcomeKind {
        &self.feedback_outcome
    }

    pub(in crate::lns) const fn stop_reason(&self) -> Option<StopReason> {
        self.stop_reason
    }

    pub(in crate::lns) fn into_report(self) -> LnsIterationReport {
        self.report
    }

    /// Returns the producer's typed status when no proposal was finalized.
    pub(in crate::lns) const fn preproposal_status(&self) -> Option<&LnsRepairStatus> {
        match self.proposals {
            IterationProposals::NoProposal => Some(&self.report.repair_status),
            IterationProposals::Uncommitted | IterationProposals::Committed(_) => None,
        }
    }

    /// Returns the occurrence that actually advanced the current state.
    pub(in crate::lns) const fn committed_occurrence(
        &self,
    ) -> Option<&LnsProposalOccurrenceIdentity> {
        match &self.proposals {
            IterationProposals::Committed(occurrence) => Some(occurrence),
            IterationProposals::NoProposal | IterationProposals::Uncommitted => None,
        }
    }
}

/// Selected application that completed successfully.
pub(in crate::lns) struct CommittedRepair {
    occurrence: LnsProposalOccurrenceIdentity,
    candidate_id: RepairCandidateId,
    best_promotion_origin: Option<LnsProposalOriginToken>,
}

impl CommittedRepair {
    pub(in crate::lns) fn new(origin: &LnsProposalOriginToken, improved_best: bool) -> Self {
        Self {
            occurrence: LnsProposalOccurrenceIdentity::from(origin),
            candidate_id: origin.candidate_id.clone(),
            best_promotion_origin: improved_best.then(|| origin.clone()),
        }
    }
}

/// Shared fields for repaired-candidate iteration reports.
pub(in crate::lns) struct RepairedReportParts {
    /// Iteration context.
    pub context: BuiltIterationContext,
    /// Backend evidence after assignment scoping.
    pub backend_evidence: Vec<RepairEvidence>,
    /// Non-authoritative backend score estimate.
    pub score_estimate: Option<MultiLevelScore>,
    /// Domain-owned post-apply score.
    pub post_apply_score: Option<EvaluatedScore>,
    /// Score delta from pre-repair to post-apply.
    pub score_delta: Option<ScoreDelta>,
    /// Checked delta arithmetic failure.
    pub score_delta_error: Option<ScoreArithmeticError>,
    /// Optional memory evidence.
    pub memory: Option<LnsMemoryReport>,
    /// Optional acceptance evidence.
    pub acceptance: Option<MultiLevelAcceptanceReport>,
    /// Candidate ID whose trial supplied this iteration's repaired evidence.
    pub representative_candidate_id: RepairCandidateId,
    /// Candidate-level evaluation evidence.
    pub candidate_evaluations: Vec<RepairCandidateEvaluation>,
    /// Best score after the iteration.
    pub best_score: EvaluatedScore,
}

/// Builds an iteration outcome for a repaired candidate.
pub(in crate::lns) fn repaired_outcome(
    parts: RepairedReportParts,
    committed_repair: Option<CommittedRepair>,
    feedback_outcome: NeighborhoodOutcomeKind,
    stop_reason: Option<StopReason>,
) -> IterationOutcome {
    let (context, scope) = parts.context.into_parts();
    let (proposals, selected_candidate_id, best_promotion_origin) = match committed_repair {
        Some(committed) => (
            IterationProposals::Committed(committed.occurrence),
            Some(committed.candidate_id),
            committed.best_promotion_origin,
        ),
        None => (IterationProposals::Uncommitted, None, None),
    };
    IterationOutcome {
        report: LnsIterationReport {
            schema_version: LNS_ITERATION_REPORT_SCHEMA_VERSION,
            iteration: context.iteration,
            neighborhood: context.neighborhood,
            backend: context.backend,
            backend_capabilities: context.backend_capabilities,
            pre_repair_score: context.pre_repair_score,
            repair_status: LnsRepairStatus::Built {
                scope,
                outcome: LnsBuiltRepairStatus::Repaired,
            },
            backend_evidence: parts.backend_evidence,
            failure_explanation: None,
            repair_score_estimate: parts.score_estimate,
            post_apply_score: parts.post_apply_score,
            score_delta: parts.score_delta,
            score_delta_error: parts.score_delta_error,
            memory: parts.memory,
            accepted: selected_candidate_id.is_some(),
            acceptance: parts.acceptance,
            selected_candidate_id,
            representative_candidate_id: Some(parts.representative_candidate_id),
            candidate_evaluations: parts.candidate_evaluations,
            best_improved: best_promotion_origin.is_some(),
            best_promotion_origin,
            archive_events: Vec::new(),
            best_score: parts.best_score,
        },
        proposals,
        feedback_outcome,
        stop_reason,
    }
}

/// Builds an iteration outcome for a failed repair attempt.
pub(in crate::lns) fn build_failed_outcome(
    context: IterationContext,
    failure: crate::LnsRepairBuildFailure,
    feedback_outcome: NeighborhoodOutcomeKind,
    stop_reason: Option<StopReason>,
    best_score: &EvaluatedScore,
    evidence: Vec<RepairEvidence>,
) -> IterationOutcome {
    failed_outcome(
        context,
        LnsRepairStatus::BuildFailed {
            failure: failure.into_evidence(),
        },
        feedback_outcome,
        stop_reason,
        best_score,
        evidence,
    )
}

fn failed_outcome(
    context: IterationContext,
    repair_status: LnsRepairStatus,
    feedback_outcome: NeighborhoodOutcomeKind,
    stop_reason: Option<StopReason>,
    best_score: &EvaluatedScore,
    evidence: Vec<RepairEvidence>,
) -> IterationOutcome {
    IterationOutcome {
        report: LnsIterationReport {
            schema_version: LNS_ITERATION_REPORT_SCHEMA_VERSION,
            iteration: context.iteration,
            neighborhood: context.neighborhood,
            backend: context.backend,
            backend_capabilities: context.backend_capabilities,
            pre_repair_score: context.pre_repair_score,
            repair_status,
            backend_evidence: evidence,
            failure_explanation: None,
            repair_score_estimate: None,
            post_apply_score: None,
            score_delta: None,
            score_delta_error: None,
            memory: None,
            accepted: false,
            acceptance: None,
            selected_candidate_id: None,
            representative_candidate_id: None,
            candidate_evaluations: Vec::new(),
            best_promotion_origin: None,
            best_improved: false,
            archive_events: Vec::new(),
            best_score: best_score.clone(),
        },
        proposals: IterationProposals::NoProposal,
        feedback_outcome,
        stop_reason,
    }
}

/// Builds an iteration outcome for a failed post-build repair attempt.
pub(in crate::lns) fn failed_built_repair_outcome(
    context: BuiltIterationContext,
    outcome: LnsBuiltRepairStatus,
    feedback_outcome: NeighborhoodOutcomeKind,
    stop_reason: Option<StopReason>,
    best_score: &EvaluatedScore,
    evidence: Vec<RepairEvidence>,
) -> IterationOutcome {
    let (iteration_context, scope) = context.into_parts();
    failed_outcome(
        iteration_context,
        LnsRepairStatus::Built { scope, outcome },
        feedback_outcome,
        stop_reason,
        best_score,
        evidence,
    )
}

/// Rejects a request that exceeds finalized selector authority.
pub(in crate::lns) fn oversized_repair_pool_outcome(
    context: BuiltIterationContext,
    best_score: &EvaluatedScore,
    evidence: Vec<RepairEvidence>,
    requested: crate::RepairPoolOptions,
    finalized_maximum: crate::RepairPoolOptions,
) -> IterationOutcome {
    failed_built_repair_outcome(
        context,
        LnsBuiltRepairStatus::InvalidBatch {
            error: crate::RepairBatchValidationError::RequestedPoolExceedsFinalizedMaximum {
                requested: u64::try_from(requested.max_candidate_count()).unwrap_or(u64::MAX),
                finalized_maximum: u64::try_from(finalized_maximum.max_candidate_count())
                    .unwrap_or(u64::MAX),
            },
        },
        NeighborhoodOutcomeKind::Unsupported,
        Some(StopReason::BackendUnavailable),
        best_score,
        evidence,
    )
}
