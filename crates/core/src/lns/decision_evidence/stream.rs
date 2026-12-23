// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Borrowed typed views over the canonical decision stream.

#![expect(
    clippy::multiple_inherent_impl,
    reason = "stream views are isolated from lifecycle and detached-family validation"
)]

use super::model::{
    LnsAppliedStepEvent, LnsArchiveDecisionEvent, LnsBestPromotionEvent, LnsProposalDecisionEvent,
    LnsStepDecisionEvent, LnsTrajectoryCommitEvent,
};
use super::{LnsDecisionEvent, LnsDecisionStream, LnsPredecisionEvent, OperatorVisitEvent};

impl LnsDecisionStream {
    /// Iterates validated predecision records in append order.
    pub fn predecision_events(&self) -> impl Iterator<Item = &LnsPredecisionEvent> {
        self.events.iter().filter_map(|event| match event {
            LnsDecisionEvent::Predecision(record) => Some(record.as_ref()),
            LnsDecisionEvent::SearchRunStartedTransition(_)
            | LnsDecisionEvent::OperatorVisit(_)
            | LnsDecisionEvent::PreLnsSelectionTransition(_)
            | LnsDecisionEvent::ProposalRefinementLineage(_)
            | LnsDecisionEvent::TrialRollbackTransition(_)
            | LnsDecisionEvent::StepDecision(_)
            | LnsDecisionEvent::ProposalDecision(_)
            | LnsDecisionEvent::AppliedStateTransition(_)
            | LnsDecisionEvent::BestPromotion(_)
            | LnsDecisionEvent::TrajectoryCommit(_)
            | LnsDecisionEvent::TrajectoryInstallationTransition(_)
            | LnsDecisionEvent::ArchiveAction(_)
            | LnsDecisionEvent::SearchableRestoreTransition(_)
            | LnsDecisionEvent::TerminalReturnedStateTransition(_) => None,
        })
    }

    /// Iterates exact operator invocations in canonical append order.
    pub fn operator_visits(&self) -> impl Iterator<Item = &OperatorVisitEvent> {
        self.events.iter().filter_map(|event| match event {
            LnsDecisionEvent::OperatorVisit(record) => Some(record.as_ref()),
            LnsDecisionEvent::Predecision(_)
            | LnsDecisionEvent::StepDecision(_)
            | LnsDecisionEvent::ProposalDecision(_)
            | LnsDecisionEvent::AppliedStateTransition(_)
            | LnsDecisionEvent::TrajectoryInstallationTransition(_)
            | LnsDecisionEvent::BestPromotion(_)
            | LnsDecisionEvent::TrajectoryCommit(_)
            | LnsDecisionEvent::ArchiveAction(_)
            | LnsDecisionEvent::SearchRunStartedTransition(_)
            | LnsDecisionEvent::TrialRollbackTransition(_)
            | LnsDecisionEvent::SearchableRestoreTransition(_)
            | LnsDecisionEvent::TerminalReturnedStateTransition(_)
            | LnsDecisionEvent::ProposalRefinementLineage(_)
            | LnsDecisionEvent::PreLnsSelectionTransition(_) => None,
        })
    }

    /// Decodes only the exact decision-stream schema implemented by this build.
    pub fn from_json(bytes: &[u8]) -> Result<Self, crate::lns::LnsEnvelopeDecodeError> {
        super::decode::decode(bytes)
    }

    /// Iterates pre-proposal decisions.
    pub fn step_decisions(&self) -> impl Iterator<Item = &LnsStepDecisionEvent> {
        self.events.iter().filter_map(|event| match event {
            LnsDecisionEvent::StepDecision(record) => Some(record.as_ref()),
            LnsDecisionEvent::Predecision(_)
            | LnsDecisionEvent::ProposalDecision(_)
            | LnsDecisionEvent::OperatorVisit(_)
            | LnsDecisionEvent::AppliedStateTransition(_)
            | LnsDecisionEvent::TrajectoryInstallationTransition(_)
            | LnsDecisionEvent::BestPromotion(_)
            | LnsDecisionEvent::TrajectoryCommit(_)
            | LnsDecisionEvent::ArchiveAction(_)
            | LnsDecisionEvent::SearchRunStartedTransition(_)
            | LnsDecisionEvent::TrialRollbackTransition(_)
            | LnsDecisionEvent::SearchableRestoreTransition(_)
            | LnsDecisionEvent::TerminalReturnedStateTransition(_)
            | LnsDecisionEvent::ProposalRefinementLineage(_)
            | LnsDecisionEvent::PreLnsSelectionTransition(_) => None,
        })
    }
    /// Iterates concrete proposal decisions.
    pub fn proposal_decisions(&self) -> impl Iterator<Item = &LnsProposalDecisionEvent> {
        self.events.iter().filter_map(|event| match event {
            LnsDecisionEvent::ProposalDecision(record) => Some(record.as_ref()),
            LnsDecisionEvent::Predecision(_)
            | LnsDecisionEvent::StepDecision(_)
            | LnsDecisionEvent::OperatorVisit(_)
            | LnsDecisionEvent::AppliedStateTransition(_)
            | LnsDecisionEvent::TrajectoryInstallationTransition(_)
            | LnsDecisionEvent::BestPromotion(_)
            | LnsDecisionEvent::TrajectoryCommit(_)
            | LnsDecisionEvent::ArchiveAction(_)
            | LnsDecisionEvent::SearchRunStartedTransition(_)
            | LnsDecisionEvent::TrialRollbackTransition(_)
            | LnsDecisionEvent::SearchableRestoreTransition(_)
            | LnsDecisionEvent::TerminalReturnedStateTransition(_)
            | LnsDecisionEvent::ProposalRefinementLineage(_)
            | LnsDecisionEvent::PreLnsSelectionTransition(_) => None,
        })
    }
    /// Iterates selected applied steps.
    pub fn applied_steps(&self) -> impl Iterator<Item = &LnsAppliedStepEvent> {
        self.events.iter().filter_map(|event| match event {
            LnsDecisionEvent::AppliedStateTransition(record) => Some(record.as_ref()),
            LnsDecisionEvent::Predecision(_)
            | LnsDecisionEvent::StepDecision(_)
            | LnsDecisionEvent::OperatorVisit(_)
            | LnsDecisionEvent::ProposalDecision(_)
            | LnsDecisionEvent::TrajectoryInstallationTransition(_)
            | LnsDecisionEvent::BestPromotion(_)
            | LnsDecisionEvent::TrajectoryCommit(_)
            | LnsDecisionEvent::ArchiveAction(_)
            | LnsDecisionEvent::SearchRunStartedTransition(_)
            | LnsDecisionEvent::TrialRollbackTransition(_)
            | LnsDecisionEvent::SearchableRestoreTransition(_)
            | LnsDecisionEvent::TerminalReturnedStateTransition(_)
            | LnsDecisionEvent::ProposalRefinementLineage(_)
            | LnsDecisionEvent::PreLnsSelectionTransition(_) => None,
        })
    }
    /// Iterates live best promotions.
    pub fn best_promotions(&self) -> impl Iterator<Item = &LnsBestPromotionEvent> {
        self.events.iter().filter_map(|event| match event {
            LnsDecisionEvent::BestPromotion(record) => Some(record.as_ref()),
            LnsDecisionEvent::Predecision(_)
            | LnsDecisionEvent::StepDecision(_)
            | LnsDecisionEvent::OperatorVisit(_)
            | LnsDecisionEvent::ProposalDecision(_)
            | LnsDecisionEvent::AppliedStateTransition(_)
            | LnsDecisionEvent::TrajectoryInstallationTransition(_)
            | LnsDecisionEvent::TrajectoryCommit(_)
            | LnsDecisionEvent::ArchiveAction(_)
            | LnsDecisionEvent::SearchRunStartedTransition(_)
            | LnsDecisionEvent::TrialRollbackTransition(_)
            | LnsDecisionEvent::SearchableRestoreTransition(_)
            | LnsDecisionEvent::TerminalReturnedStateTransition(_)
            | LnsDecisionEvent::ProposalRefinementLineage(_)
            | LnsDecisionEvent::PreLnsSelectionTransition(_) => None,
        })
    }
    /// Iterates trajectory commits.
    pub fn trajectory_commits(&self) -> impl Iterator<Item = &LnsTrajectoryCommitEvent> {
        self.events.iter().filter_map(|event| match event {
            LnsDecisionEvent::TrajectoryCommit(record) => Some(record.as_ref()),
            LnsDecisionEvent::Predecision(_)
            | LnsDecisionEvent::StepDecision(_)
            | LnsDecisionEvent::OperatorVisit(_)
            | LnsDecisionEvent::ProposalDecision(_)
            | LnsDecisionEvent::AppliedStateTransition(_)
            | LnsDecisionEvent::TrajectoryInstallationTransition(_)
            | LnsDecisionEvent::BestPromotion(_)
            | LnsDecisionEvent::ArchiveAction(_)
            | LnsDecisionEvent::SearchRunStartedTransition(_)
            | LnsDecisionEvent::TrialRollbackTransition(_)
            | LnsDecisionEvent::SearchableRestoreTransition(_)
            | LnsDecisionEvent::TerminalReturnedStateTransition(_)
            | LnsDecisionEvent::ProposalRefinementLineage(_)
            | LnsDecisionEvent::PreLnsSelectionTransition(_) => None,
        })
    }
    /// Iterates archive actions.
    pub fn archive_actions(&self) -> impl Iterator<Item = &LnsArchiveDecisionEvent> {
        self.events.iter().filter_map(|event| match event {
            LnsDecisionEvent::ArchiveAction(record) => Some(record.as_ref()),
            LnsDecisionEvent::Predecision(_)
            | LnsDecisionEvent::StepDecision(_)
            | LnsDecisionEvent::OperatorVisit(_)
            | LnsDecisionEvent::ProposalDecision(_)
            | LnsDecisionEvent::AppliedStateTransition(_)
            | LnsDecisionEvent::TrajectoryInstallationTransition(_)
            | LnsDecisionEvent::BestPromotion(_)
            | LnsDecisionEvent::TrajectoryCommit(_)
            | LnsDecisionEvent::SearchRunStartedTransition(_)
            | LnsDecisionEvent::TrialRollbackTransition(_)
            | LnsDecisionEvent::SearchableRestoreTransition(_)
            | LnsDecisionEvent::TerminalReturnedStateTransition(_)
            | LnsDecisionEvent::ProposalRefinementLineage(_)
            | LnsDecisionEvent::PreLnsSelectionTransition(_) => None,
        })
    }
}
