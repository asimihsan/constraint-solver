// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Ordinary root-branch predecision record construction.

use super::{DecisionRecordOrdinal, LnsDecisionEvent, OnlineDecisionRecorder};
use crate::{
    LnsPredecisionEvent, OperatorSelectionVisitOccurrence, PREDECISION_EVENT_SCHEMA_VERSION,
    PredecisionConfigurationSelectedEvent, PredecisionConfigurationSelection,
    PredecisionEventContext, PredecisionFactoredDomain, PredecisionNeighborhoodDomainEvent,
    PredecisionOperatorDomain, PredecisionOperatorDomainEvent, PredecisionProposalPool,
    PredecisionProposalPoolEvent, PredecisionRepairDomainEvent, PredecisionRunStartAuthority,
    PredecisionRunStartEvent, PredecisionStateRef,
};

const ORDINARY_ROOT_BRANCH_ID: &str = "branch:ordinary-root";

impl OnlineDecisionRecorder {
    pub(super) fn append_predecision_bootstrap(
        &mut self,
        authority: PredecisionRunStartAuthority,
        selection: PredecisionConfigurationSelection,
    ) {
        let state = authority.state.clone();
        let Some(run_context) = self.predecision_context(&state) else {
            return;
        };
        self.append(LnsDecisionEvent::Predecision(Box::new(
            LnsPredecisionEvent::RunStart(Box::new(PredecisionRunStartEvent {
                schema_version: PREDECISION_EVENT_SCHEMA_VERSION,
                record_ordinal: DecisionRecordOrdinal(0),
                context: run_context,
                state: state.clone(),
                domain: authority.configurations,
            })),
        )));
        let Some(selected_context) = self.predecision_context(&state) else {
            return;
        };
        self.append(LnsDecisionEvent::Predecision(Box::new(
            LnsPredecisionEvent::ConfigurationSelected(Box::new(
                PredecisionConfigurationSelectedEvent {
                    schema_version: PREDECISION_EVENT_SCHEMA_VERSION,
                    record_ordinal: DecisionRecordOrdinal(0),
                    context: selected_context,
                    state,
                    domain_digest: selection.domain_digest().clone(),
                    effective_config_id: self.context.effective_config_id.clone(),
                    selection,
                },
            )),
        )));
    }

    pub(super) fn append_predecision_operator_domain(
        &mut self,
        state: PredecisionStateRef,
        domain: PredecisionOperatorDomain,
    ) {
        let Some(context) = self.predecision_context(&state) else {
            return;
        };
        self.append(LnsDecisionEvent::Predecision(Box::new(
            LnsPredecisionEvent::OperatorDomain(Box::new(PredecisionOperatorDomainEvent {
                schema_version: PREDECISION_EVENT_SCHEMA_VERSION,
                record_ordinal: DecisionRecordOrdinal(0),
                context,
                state,
                effective_config_id: self.context.effective_config_id.clone(),
                domain,
            })),
        )));
    }

    pub(super) fn append_predecision_neighborhood_domain(
        &mut self,
        state: PredecisionStateRef,
        occurrence: OperatorSelectionVisitOccurrence,
        selected_action: crate::LnsOperatorAction,
        domain: PredecisionFactoredDomain,
    ) {
        let Some(context) = self.predecision_context(&state) else {
            return;
        };
        self.append(LnsDecisionEvent::Predecision(Box::new(
            LnsPredecisionEvent::NeighborhoodDomain(Box::new(PredecisionNeighborhoodDomainEvent {
                schema_version: PREDECISION_EVENT_SCHEMA_VERSION,
                record_ordinal: DecisionRecordOrdinal(0),
                context,
                state,
                effective_config_id: self.context.effective_config_id.clone(),
                occurrence,
                selected_action,
                domain,
            })),
        )));
    }

    pub(super) fn append_predecision_repair_domain(
        &mut self,
        state: PredecisionStateRef,
        selected_action: crate::LnsOperatorAction,
        request_digest: [u8; 32],
        domain: PredecisionFactoredDomain,
    ) {
        let Some(context) = self.predecision_context(&state) else {
            return;
        };
        self.append(LnsDecisionEvent::Predecision(Box::new(
            LnsPredecisionEvent::RepairDomain(Box::new(PredecisionRepairDomainEvent {
                schema_version: PREDECISION_EVENT_SCHEMA_VERSION,
                record_ordinal: DecisionRecordOrdinal(0),
                context,
                state,
                effective_config_id: self.context.effective_config_id.clone(),
                selected_action,
                request_digest,
                domain,
            })),
        )));
    }

    pub(super) fn append_predecision_proposal_pool(
        &mut self,
        state: PredecisionStateRef,
        selected_action: crate::LnsOperatorAction,
        pool: PredecisionProposalPool,
    ) {
        let Some(context) = self.predecision_context(&state) else {
            return;
        };
        self.append(LnsDecisionEvent::Predecision(Box::new(
            LnsPredecisionEvent::ProposalPool(Box::new(PredecisionProposalPoolEvent {
                schema_version: PREDECISION_EVENT_SCHEMA_VERSION,
                record_ordinal: DecisionRecordOrdinal(0),
                context,
                state,
                effective_config_id: self.context.effective_config_id.clone(),
                selected_action,
                pool,
            })),
        )));
    }

    fn predecision_context(
        &mut self,
        state: &PredecisionStateRef,
    ) -> Option<PredecisionEventContext> {
        let observer_ordinal = self.next_predecision_observer_ordinal;
        let Some(next_ordinal) = observer_ordinal.checked_add(1) else {
            self.fail(crate::LnsDecisionStreamError::IdentityIntegerOverflow);
            return None;
        };
        self.next_predecision_observer_ordinal = next_ordinal;
        Some(PredecisionEventContext {
            run_id: self.context.run_id.clone(),
            branch_id: ORDINARY_ROOT_BRANCH_ID.to_owned(),
            parent_event_ordinal: None,
            visit: state.visit().clone(),
            policy_id: state.policy_id().to_owned(),
            observer_ordinal,
        })
    }
}
