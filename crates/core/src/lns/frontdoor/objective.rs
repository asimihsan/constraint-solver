// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Objective-aware LNS frontdoors.

use crate::repair::RepairBatchBackend;

use super::{
    super::{
        DecisionEvidenceBoundedSelector, LnsDecisionEvidenceContext, LnsLifecycleObserver,
        LnsOptions, LnsProblem, LnsReport, LnsRunError, ObjectiveStateEvaluator,
        objective_evidence::ObjectiveRuntimeAuthority,
        orchestrator::{
            run_lns_with_decision_and_objective_context,
            run_lns_with_decision_objective_and_phase_root_context,
            run_with_objective_and_operator_lifecycles,
        },
    },
    require_no_refinement_without_registry,
};

/// Runs objective-aware evidence LNS with both caller-defined lifecycle families.
#[expect(
    clippy::too_many_arguments,
    reason = "objective and lifecycle authorities remain explicit"
)]
pub fn run_lns_with_decision_and_objective_evidence_and_operators<P, S, B, E, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    context: LnsDecisionEvidenceContext,
    evaluator: &mut E,
    registries: &mut super::super::OperatorLifecycleRegistries<P>,
    observer: &mut O,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
    E: ObjectiveStateEvaluator<P>,
    O: LnsLifecycleObserver,
{
    context.validate()?;
    let contract = context
        .validated_objective_observation_contract()?
        .ok_or(LnsRunError::ObjectiveContractRequired)?;
    let bindings = registries.preflight(&options)?;
    let bindings_parts = bindings.into_parts();
    let resources = super::super::PreLnsResourceLimitsV1::derive(&options.pre_lns_operators)?;
    let capacity = super::super::decision_evidence::preflight_decision_evidence_capacity::<P, S>(
        selector, &options,
    )?;
    let run_id = context.run_id.clone();
    let seed = options.budget.seed;
    let evidence_policy = super::super::LnsEvidencePolicyConfig::default();
    let (pre_lns_registry, refinement_registry) = registries.runtime_parts();
    let mut online = super::super::decision_evidence::OnlineDecisionObserver::new(
        observer,
        context,
        capacity,
        evidence_policy,
    );
    let mut objective = ObjectiveRuntimeAuthority::enabled(contract, evaluator);
    let mut pre_lns = super::super::pre_lns::PreLnsRuntime::new(
        pre_lns_registry,
        bindings_parts.0,
        seed,
        run_id,
        resources,
    );
    let mut refinement = super::super::operator_lifecycle::ProposalRefinementRuntime::new(
        refinement_registry,
        bindings_parts.1,
        seed,
        evidence_policy,
    );
    let mut report = run_with_objective_and_operator_lifecycles(
        problem,
        selector,
        backend,
        options,
        &mut online,
        &mut objective,
        &mut pre_lns,
        &mut refinement,
    )?;
    report.decision_stream = Some(online.finish()?);
    Ok(report)
}

/// Runs deterministic LNS with exact decision and normalized-objective evidence.
///
/// The context and its enabled objective contract are validated before evidence
/// capacity, domain inspection, mutation, RNG consumption, or callbacks. Runtime
/// capture is performed only at authoritative score-evaluation seams.
#[expect(
    clippy::too_many_arguments,
    reason = "objective and lifecycle evidence authorities stay explicit at the public frontdoor"
)]
pub fn run_lns_with_decision_and_objective_evidence<P, S, B, E, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    context: LnsDecisionEvidenceContext,
    evaluator: &mut E,
    observer: &mut O,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
    E: ObjectiveStateEvaluator<P>,
    O: LnsLifecycleObserver,
{
    context.validate()?;
    let contract = context
        .validated_objective_observation_contract()?
        .ok_or(LnsRunError::ObjectiveContractRequired)?;
    require_no_refinement_without_registry(&options)?;
    let capacity = super::super::decision_evidence::preflight_decision_evidence_capacity::<P, S>(
        selector, &options,
    )?;
    let mut online = super::super::decision_evidence::OnlineDecisionObserver::new(
        observer,
        context,
        capacity,
        super::super::LnsEvidencePolicyConfig::default(),
    );
    let mut authority = ObjectiveRuntimeAuthority::enabled(contract, evaluator);
    let mut report = run_lns_with_decision_and_objective_context(
        problem,
        selector,
        backend,
        options,
        &mut online,
        &mut authority,
    )?;
    report.decision_stream = Some(online.finish()?);
    Ok(report)
}

/// Runs objective- and decision-evidence LNS with authoritative phase-root observations.
///
/// All context, objective-contract, action-domain, and decision-capacity checks
/// finish before domain mutation, RNG consumption, backend work, or callbacks.
#[expect(
    clippy::too_many_arguments,
    reason = "objective, lifecycle, and phase-root authorities stay explicit"
)]
pub fn run_lns_with_decision_objective_and_phase_root_evidence<P, S, B, E, O, R>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    context: LnsDecisionEvidenceContext,
    evaluator: &mut E,
    observer: &mut O,
    phase_root_observer: &mut R,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P> + super::super::LnsPhaseRootActionDomain,
    B: RepairBatchBackend,
    E: ObjectiveStateEvaluator<P>,
    O: LnsLifecycleObserver,
    R: super::super::LnsPhaseRootObserver<P>,
{
    context.validate()?;
    let contract = context
        .validated_objective_observation_contract()?
        .ok_or(LnsRunError::ObjectiveContractRequired)?;
    require_no_refinement_without_registry(&options)?;
    let actions = selector
        .phase_root_configured_actions()
        .ok_or(super::super::PhaseRootObservationError::ActionProjectionUnavailable)
        .and_then(super::super::phase_root_observation::configured_action_entries)?;
    let capacity = super::super::decision_evidence::preflight_decision_evidence_capacity::<P, S>(
        selector, &options,
    )?;
    let mut online = super::super::decision_evidence::OnlineDecisionObserver::new(
        observer,
        context,
        capacity,
        super::super::LnsEvidencePolicyConfig::default(),
    );
    let mut authority = ObjectiveRuntimeAuthority::enabled(contract, evaluator);
    let mut report = run_lns_with_decision_objective_and_phase_root_context(
        problem,
        selector,
        backend,
        options,
        &mut online,
        &mut authority,
        phase_root_observer,
        &actions,
    )?;
    report.decision_stream = Some(online.finish()?);
    Ok(report)
}
