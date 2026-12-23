// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Validation of dense record order and searchable-state lifecycle joins.

#[path = "lifecycle_validation/archive.rs"]
mod archive;
#[path = "lifecycle_validation/operator.rs"]
mod operator;
#[path = "lifecycle_validation/operator_authority.rs"]
mod operator_authority;
#[path = "lifecycle_validation/pre_lns.rs"]
mod pre_lns;
#[path = "lifecycle_validation/predecision.rs"]
mod predecision_events;
#[path = "lifecycle_validation/restore.rs"]
mod restore;
#[path = "lifecycle_validation/state.rs"]
mod state;
#[path = "lifecycle_validation/support.rs"]
mod support;
#[path = "lifecycle_validation/terminal.rs"]
mod terminal;
#[path = "lifecycle_validation/transitions.rs"]
mod transitions;
use state::LifecycleValidationState;

use super::event_access::ensure_event_run;
use super::{
    LNS_DECISION_STREAM_SCHEMA_VERSION, LnsDecisionEvent, LnsDecisionStream,
    LnsDecisionStreamError, SearchStateVisitId,
};

impl LnsDecisionStream {
    /// Proves canonical closure, dense record order, and visit continuity.
    pub fn validate(&self) -> Result<(), LnsDecisionStreamError> {
        if self.schema_version != LNS_DECISION_STREAM_SCHEMA_VERSION {
            return Err(LnsDecisionStreamError::UnsupportedVersion {
                expected: LNS_DECISION_STREAM_SCHEMA_VERSION,
                actual: self.schema_version,
            });
        }
        if self.run_id.trim().is_empty() || self.effective_config_id.trim().is_empty() {
            return Err(LnsDecisionStreamError::MissingIdentity);
        }
        support::validate_dense_record_ordinals(&self.events)?;
        predecision_events::validate(&self.events, &self.effective_config_id, &self.run_id)?;
        validate_lifecycle(self)?;
        super::validation::validate_online_semantics(self)
    }
}

fn validate_lifecycle(stream: &LnsDecisionStream) -> Result<(), LnsDecisionStreamError> {
    let Some(LnsDecisionEvent::SearchRunStartedTransition(start)) = stream.events.first() else {
        return Err(LnsDecisionStreamError::MissingRunStartedState);
    };
    if start.visit.run_id != stream.run_id || start.visit.ordinal != SearchStateVisitId::RUN_START {
        return Err(LnsDecisionStreamError::InvalidRunStartedVisit);
    }
    let Some(LnsDecisionEvent::TerminalReturnedStateTransition(terminal)) = stream.events.last()
    else {
        return Err(LnsDecisionStreamError::MissingTerminalClosure);
    };
    let mut state = LifecycleValidationState::new(start);
    for event in stream.events.iter().skip(1) {
        ensure_event_run(event, &stream.run_id)?;
        if state.pending_pre_lns_visit.is_some()
            && !matches!(event, LnsDecisionEvent::PreLnsSelectionTransition(_))
        {
            return Err(LnsDecisionStreamError::MissingPreLnsSelectionTransition);
        }
        restore::validate_recovery_event(event, &state)?;
        match event {
            LnsDecisionEvent::Predecision(_) => {}
            LnsDecisionEvent::SearchRunStartedTransition(_) => {
                return Err(LnsDecisionStreamError::DuplicateRunStartedTransition);
            }
            LnsDecisionEvent::OperatorVisit(record) => {
                operator::validate_operator_visit(
                    record,
                    &stream.evidence_policy,
                    state.seen_steps.is_empty(),
                    &mut state,
                )?;
            }
            LnsDecisionEvent::PreLnsSelectionTransition(record) => {
                pre_lns::validate_transition(
                    record,
                    &stream.run_id,
                    state.seen_steps.is_empty(),
                    &mut state.pending_pre_lns_visit,
                    &mut state.searchable,
                    &mut state.live_score,
                    &mut state.live_fingerprint,
                    &mut state.last_minted,
                    &mut state.realized_operator_visits,
                )?;
                if record.resulting_visit.is_some() {
                    state.live_selection = state::LiveSelection::PreLnsSeed;
                }
            }
            LnsDecisionEvent::ProposalRefinementLineage(record) => {
                transitions::validate_refinement(record, &mut state)?;
            }
            LnsDecisionEvent::TrialRollbackTransition(record) => {
                transitions::validate_rollback(record, &mut state)?;
            }
            LnsDecisionEvent::ProposalDecision(record) => {
                operator::validate_proposal_decision(record, &mut state)?;
            }
            LnsDecisionEvent::AppliedStateTransition(record) => {
                transitions::validate_applied(record, &mut state)?;
            }
            LnsDecisionEvent::TrajectoryCommit(record) => {
                transitions::validate_trajectory_commit(record, &mut state)?;
            }
            LnsDecisionEvent::TrajectoryInstallationTransition(record) => {
                transitions::validate_trajectory_installation(record, &mut state)?;
            }
            LnsDecisionEvent::BestPromotion(record) => {
                transitions::validate_promotion(record, &state)?;
            }
            LnsDecisionEvent::SearchableRestoreTransition(record) => {
                restore::validate_restore(record, &mut state)?;
            }
            LnsDecisionEvent::ArchiveAction(record) => {
                archive::validate_archive(record, &mut state)?;
            }
            LnsDecisionEvent::TerminalReturnedStateTransition(record) => {
                terminal::validate_terminal(record, terminal, start, &state)?;
            }
            LnsDecisionEvent::StepDecision(record) => {
                transitions::validate_step(record, &mut state)?;
            }
        }
    }
    terminal::validate_final_closure(&state, stream)?;
    Ok(())
}
