// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact selected-proposal joins for reward evidence.

#![expect(
    clippy::multiple_inherent_impl,
    clippy::wildcard_enum_match_arm,
    reason = "projection is a focused additive API over an externally validated closed stream"
)]

use thiserror::Error;

use crate::{
    LnsAppliedStepDisposition, LnsDecisionEvent, LnsDecisionStream, LnsDecisionStreamError,
    LnsIterationReport, LnsProposalDecisionIdentity, NeighborhoodOutcomeKind,
};

use super::ledger::RewardProposalProjection;
use super::{OperatorRewardEvent, OperatorRewardLedger, OperatorRewardObservation};

/// Exact reward-to-decision-stream projection failure.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum OperatorRewardProjectionError {
    /// The source decision stream was not canonical.
    #[error("invalid source decision stream: {source}")]
    InvalidDecisionStream {
        /// Canonical decision-stream validation failure.
        source: LnsDecisionStreamError,
    },
    /// An accepted iteration had no exact selected/applied stream occurrence.
    #[error("selected iteration has no matching applied proposal occurrence")]
    MissingSelectedAppliedProposal,
    /// More than one applied occurrence matched the report.
    #[error("selected iteration matches multiple applied proposal occurrences")]
    AmbiguousSelectedAppliedProposal,
    /// The applied proposal had no exact proposal-decision source row.
    #[error("applied proposal has no matching proposal-decision row")]
    MissingProposalDecision,
    /// More than one proposal-decision row had the applied identity.
    #[error("applied proposal identity is duplicated in proposal-decision rows")]
    DuplicateProposalDecision,
    /// The report did not identify exactly one selected candidate evaluation.
    #[error("iteration report does not identify one exact selected proposal origin")]
    InvalidReportSelectedProposal,
    /// A speculative selected proposal was not part of the installed trajectory.
    #[error("speculative selected proposal is not part of an installed trajectory")]
    SpeculativeProposalNotInstalled,
}

impl OperatorRewardLedger {
    /// Records reward rows joined to the exact selected/applied proposal.
    ///
    /// This API never consults `representative_candidate_id`. Rejected and
    /// no-candidate reports retain ordinary reward evidence without a selected
    /// proposal projection.
    pub fn record_iteration_with_decision_stream(
        &mut self,
        observation: OperatorRewardObservation,
        report: &LnsIterationReport,
        outcome: NeighborhoodOutcomeKind,
        budget_iterations: u64,
        stream: &LnsDecisionStream,
    ) -> Result<Vec<OperatorRewardEvent>, OperatorRewardProjectionError> {
        stream
            .validate()
            .map_err(|source| OperatorRewardProjectionError::InvalidDecisionStream { source })?;
        let proposal = selected_projection(report, stream)?;
        Ok(self.record_iteration_projected(
            observation,
            report,
            outcome,
            budget_iterations,
            proposal,
        ))
    }
}

fn selected_projection(
    report: &LnsIterationReport,
    stream: &LnsDecisionStream,
) -> Result<Option<RewardProposalProjection>, OperatorRewardProjectionError> {
    let Some(_selected_candidate) = report.selected_candidate_id.as_ref() else {
        return Ok(None);
    };
    let mut selected_evaluations = report
        .candidate_evaluations
        .iter()
        .filter(|evaluation| evaluation.selected());
    let selected_evaluation = selected_evaluations
        .next()
        .ok_or(OperatorRewardProjectionError::InvalidReportSelectedProposal)?;
    if selected_evaluations.next().is_some()
        || report.selected_candidate_id.as_ref() != Some(&selected_evaluation.candidate_id)
    {
        return Err(OperatorRewardProjectionError::InvalidReportSelectedProposal);
    }
    let expected = LnsProposalDecisionIdentity::from_origin(
        stream.run_id.clone(),
        &selected_evaluation.proposal_origin,
    );
    let mut applied = stream.events.iter().filter_map(|event| match event {
        LnsDecisionEvent::AppliedStateTransition(applied)
            if applied.selected_proposal == expected =>
        {
            Some(applied.as_ref())
        }
        _ => None,
    });
    let selected_applied = applied
        .next()
        .ok_or(OperatorRewardProjectionError::MissingSelectedAppliedProposal)?;
    if applied.next().is_some() {
        return Err(OperatorRewardProjectionError::AmbiguousSelectedAppliedProposal);
    }
    validate_installation(stream, selected_applied)?;
    let proposal = exact_proposal(stream, &expected)?;
    let owned_objective_deltas = (!stream.objective_observation.is_disabled())
        .then(|| proposal.owned_objective_deltas().to_vec());
    Ok(Some(RewardProposalProjection {
        identity: expected,
        owned_objective_deltas,
    }))
}

fn validate_installation(
    stream: &LnsDecisionStream,
    applied: &crate::LnsAppliedStepEvent,
) -> Result<(), OperatorRewardProjectionError> {
    if applied.disposition == LnsAppliedStepDisposition::LiveCommitted {
        return Ok(());
    }
    let committed = stream.events.iter().any(|event| match event {
        LnsDecisionEvent::TrajectoryCommit(commit) => {
            commit.speculative_steps.contains(&applied.step)
                && stream.events.iter().any(|candidate| {
                    matches!(candidate, LnsDecisionEvent::TrajectoryInstallationTransition(
                        installation
                    ) if installation.phase_instance_ordinal == commit.phase_instance_ordinal)
                })
        }
        _ => false,
    });
    if committed {
        Ok(())
    } else {
        Err(OperatorRewardProjectionError::SpeculativeProposalNotInstalled)
    }
}

fn exact_proposal<'stream>(
    stream: &'stream LnsDecisionStream,
    selected: &LnsProposalDecisionIdentity,
) -> Result<&'stream crate::LnsProposalDecisionEvent, OperatorRewardProjectionError> {
    let mut proposals = stream.events.iter().filter_map(|event| match event {
        LnsDecisionEvent::ProposalDecision(proposal) if proposal.identity == *selected => {
            Some(proposal.as_ref())
        }
        _ => None,
    });
    let proposal = proposals
        .next()
        .ok_or(OperatorRewardProjectionError::MissingProposalDecision)?;
    if proposals.next().is_some() {
        return Err(OperatorRewardProjectionError::DuplicateProposalDecision);
    }
    Ok(proposal)
}
