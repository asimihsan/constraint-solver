// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Provider bundle and branch-local ordinary online runtime.

use crate::{
    DecisionEvidenceBoundedSelector, LnsLifecycleObserver, LnsOperatorAction, LnsRunError,
    LnsStepDecisionIdentity, OperatorSelectionAttemptResult, OperatorSelectionVisitOccurrence,
    PredecisionConfigurationSelection, PredecisionNeighborhoodDomainRequest,
    PredecisionOperatorDomainRequest, PredecisionProposalCandidate, PredecisionProposalPoolRequest,
    PredecisionRepairDomainRequest, PredecisionRunStartAuthority, PredecisionRunStartRequest,
    PredecisionStateRequest, RepairCandidate, RepairSubproblem, SearchStateVisitIdentity,
};

use super::{
    PredecisionNeighborhoodDomainProvider, PredecisionOperatorDomainProvider,
    PredecisionProposalPoolProjection, PredecisionProposalPoolProvider,
    PredecisionRepairDomainProvider, PredecisionStateProvider,
};

/// Independent pure providers installed by one domain adapter.
#[derive(Clone, Copy)]
pub struct PredecisionProviderBundle<'provider, P: ?Sized> {
    state: &'provider dyn PredecisionStateProvider<P>,
    operator: &'provider dyn PredecisionOperatorDomainProvider<P>,
    neighborhood: &'provider dyn PredecisionNeighborhoodDomainProvider<P>,
    repair: &'provider dyn PredecisionRepairDomainProvider<P>,
    proposal: &'provider dyn PredecisionProposalPoolProvider<P>,
    policy_id: &'provider str,
    prechoice_domain_id: &'provider str,
}

impl<'provider, P: ?Sized> PredecisionProviderBundle<'provider, P> {
    /// Creates an explicit bundle; no provider is inferred from another.
    #[expect(
        clippy::too_many_arguments,
        reason = "each independent authority and identity remains explicit"
    )]
    pub fn new(
        state: &'provider dyn PredecisionStateProvider<P>,
        operator: &'provider dyn PredecisionOperatorDomainProvider<P>,
        neighborhood: &'provider dyn PredecisionNeighborhoodDomainProvider<P>,
        repair: &'provider dyn PredecisionRepairDomainProvider<P>,
        proposal: &'provider dyn PredecisionProposalPoolProvider<P>,
        policy_id: &'provider str,
        prechoice_domain_id: &'provider str,
    ) -> Result<Self, crate::PredecisionProviderRequestError> {
        if policy_id.trim().is_empty() || prechoice_domain_id.trim().is_empty() {
            return Err(crate::PredecisionProviderRequestError::InvalidRequest);
        }
        Ok(Self {
            state,
            operator,
            neighborhood,
            repair,
            proposal,
            policy_id,
            prechoice_domain_id,
        })
    }

    pub(in crate::lns) fn bootstrap(
        self,
        problem: &P,
        run_id: &str,
        effective_config_id: &str,
    ) -> Result<
        (
            PredecisionOnlineRuntime<'provider, P>,
            PredecisionRunStartAuthority,
            PredecisionConfigurationSelection,
        ),
        LnsRunError,
    > {
        let visit = SearchStateVisitIdentity {
            run_id: run_id.to_owned(),
            ordinal: crate::SearchStateVisitId::RUN_START,
        };
        let coordinate = ordinary_coordinate(run_id, 0);
        let state_request = PredecisionStateRequest::new(
            visit,
            coordinate,
            self.policy_id,
            self.prechoice_domain_id,
        )?;
        let state = self.state.query_state_ref(problem, &state_request)?;
        let run_start_request = PredecisionRunStartRequest::new(state)?;
        let authority = self.state.query_run_start(problem, &run_start_request)?;
        let selection =
            PredecisionConfigurationSelection::new(&authority, effective_config_id.to_owned())?;
        Ok((PredecisionOnlineRuntime::new(self), authority, selection))
    }
}

pub(in crate::lns) struct PredecisionOnlineRuntime<'provider, P: ?Sized> {
    providers: PredecisionProviderBundle<'provider, P>,
    state: Option<crate::PredecisionStateRef>,
    selected_action: Option<LnsOperatorAction>,
}

impl<'provider, P: ?Sized> PredecisionOnlineRuntime<'provider, P> {
    const fn new(providers: PredecisionProviderBundle<'provider, P>) -> Self {
        Self {
            providers,
            state: None,
            selected_action: None,
        }
    }

    pub(in crate::lns) fn begin_ordinary_step<S, O>(
        &mut self,
        problem: &P,
        selector: &S,
        iteration: u64,
        observer: &mut O,
    ) -> Result<Vec<crate::OperatorEligibility>, LnsRunError>
    where
        S: DecisionEvidenceBoundedSelector<P>,
        O: LnsLifecycleObserver + ?Sized,
    {
        let visit = observer.active_search_state_visit().ok_or(
            crate::LnsDecisionStreamError::InvalidVisitContinuity {
                reason: crate::VisitContinuityViolation::Unanchored,
            },
        )?;
        let coordinate = ordinary_coordinate(&visit.run_id, iteration);
        let state_request = PredecisionStateRequest::new(
            visit,
            coordinate.clone(),
            self.providers.policy_id,
            self.providers.prechoice_domain_id,
        )?;
        let state = self
            .providers
            .state
            .query_state_ref(problem, &state_request)?;
        let configured_actions = selector
            .predecision_operator_actions()
            .ok_or(LnsRunError::PredecisionOperatorProjectionUnavailable)?;
        let operator_request =
            PredecisionOperatorDomainRequest::new(state.clone(), coordinate, configured_actions)?;
        let domain = self
            .providers
            .operator
            .query_operator_domain(problem, &operator_request)?;
        observer.on_predecision_operator_domain(&state, &domain);
        let eligibility = domain
            .entries()
            .iter()
            .map(|entry| match entry.eligibility {
                crate::PredecisionOperatorEligibility::Eligible => {
                    crate::OperatorEligibility::Eligible
                }
                crate::PredecisionOperatorEligibility::Ineligible { reason } => {
                    crate::OperatorEligibility::Ineligible {
                        reason: match reason {
                            crate::PredecisionOperatorIneligibilityReason::PreconditionsUnsatisfied => {
                                crate::OperatorIneligibilityReason::PreconditionsUnsatisfied
                            }
                            crate::PredecisionOperatorIneligibilityReason::CapabilityUnavailable => {
                                crate::OperatorIneligibilityReason::CapabilityUnavailable
                            }
                            crate::PredecisionOperatorIneligibilityReason::Disabled => {
                                crate::OperatorIneligibilityReason::Disabled
                            }
                        },
                    }
                }
            })
            .collect();
        self.state = Some(state);
        self.selected_action = None;
        Ok(eligibility)
    }

    pub(in crate::lns) fn neighborhood_attempt<O>(
        &self,
        problem: &P,
        action: &LnsOperatorAction,
        occurrence: &OperatorSelectionVisitOccurrence,
        observer: &mut O,
    ) -> Result<(), LnsRunError>
    where
        O: LnsLifecycleObserver + ?Sized,
    {
        let state = self.active_state()?.clone();
        let request = PredecisionNeighborhoodDomainRequest::new_with_occurrence(
            state.clone(),
            action.clone(),
            state.coordinate().clone(),
            occurrence.clone(),
        )?;
        let domain = self
            .providers
            .neighborhood
            .query_neighborhood_domain(problem, &request)?;
        observer.on_predecision_neighborhood_domain(&state, occurrence, action, &domain);
        Ok(())
    }

    pub(in crate::lns) fn finish_selection(
        &mut self,
        result: &OperatorSelectionAttemptResult,
    ) -> Result<(), LnsRunError> {
        self.selected_action = result
            .transcript
            .attempts
            .iter()
            .find(|attempt| attempt.selected_receipt.is_some())
            .map(|attempt| attempt.action.clone());
        if self.selected_action.is_some() != result.neighborhood.is_some() {
            return Err(crate::OperatorSelectionTranscriptError::InvalidDecisionEvidence.into());
        }
        Ok(())
    }

    pub(in crate::lns) fn repair_domain<O>(
        &self,
        problem: &P,
        neighborhood: &crate::Neighborhood,
        subproblem: &RepairSubproblem,
        observer: &mut O,
    ) -> Result<(), LnsRunError>
    where
        O: LnsLifecycleObserver + ?Sized,
    {
        let state = self.active_state()?;
        let action = self.selected_action()?;
        let request = PredecisionRepairDomainRequest::new(
            state.clone(),
            action.clone(),
            state.coordinate().clone(),
            neighborhood,
            subproblem,
        )?;
        let domain = self.providers.repair.query_repair_domain(
            problem,
            &request,
            neighborhood,
            subproblem,
        )?;
        let request_digest = request.canonical_digest()?;
        observer.on_predecision_repair_domain(state, action, &request_digest, &domain);
        Ok(())
    }

    pub(in crate::lns) fn proposal_pool<O>(
        &self,
        problem: &P,
        candidates: &[RepairCandidate],
        declared_bound: u64,
        observer: &mut O,
    ) -> Result<(), LnsRunError>
    where
        O: LnsLifecycleObserver + ?Sized,
    {
        let state = self.active_state()?;
        let action = self.selected_action()?;
        let rows = candidates
            .iter()
            .enumerate()
            .map(|(ordinal, candidate)| {
                Ok(PredecisionProposalCandidate {
                    canonical_ordinal: u64::try_from(ordinal)
                        .map_err(|_error| crate::PredecisionProviderRequestError::InvalidRequest)?,
                    candidate_id: candidate.id.clone(),
                    assignment_fingerprint: candidate.assignment_fingerprint.clone(),
                    repair_pool_rank: candidate.repair_pool_rank,
                })
            })
            .collect::<Result<Vec<_>, crate::PredecisionProviderRequestError>>()?;
        let projection =
            PredecisionProposalPoolProjection::new(state.clone(), rows, declared_bound)?;
        let request = PredecisionProposalPoolRequest::new(state.clone(), &projection)?;
        let pool = self
            .providers
            .proposal
            .query_proposal_pool(problem, &request, &projection)?;
        observer.on_predecision_proposal_pool(state, action, &pool);
        Ok(())
    }

    fn active_state(&self) -> Result<&crate::PredecisionStateRef, LnsRunError> {
        self.state.as_ref().ok_or_else(|| {
            crate::LnsDecisionStreamError::InvalidVisitContinuity {
                reason: crate::VisitContinuityViolation::Unanchored,
            }
            .into()
        })
    }

    fn selected_action(&self) -> Result<&LnsOperatorAction, LnsRunError> {
        self.selected_action
            .as_ref()
            .ok_or_else(|| crate::OperatorSelectionTranscriptError::InvalidDecisionEvidence.into())
    }
}

fn ordinary_coordinate(run_id: &str, iteration: u64) -> LnsStepDecisionIdentity {
    LnsStepDecisionIdentity {
        run_id: run_id.to_owned(),
        outer_iteration: iteration,
        execution: crate::LnsDecisionExecutionContext::Ordinary,
        phase_instance_ordinal: None,
        trajectory_ordinal: None,
        step_decision_ordinal: 0,
    }
}
