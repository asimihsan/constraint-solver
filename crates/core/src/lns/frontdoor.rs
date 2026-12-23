// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Source-compatible and decision-evidence LNS frontdoors.

#[path = "frontdoor/objective.rs"]
mod objective;
#[path = "frontdoor/preflight.rs"]
mod preflight;

pub use objective::{
    run_lns_with_decision_and_objective_evidence,
    run_lns_with_decision_and_objective_evidence_and_operators,
    run_lns_with_decision_objective_and_phase_root_evidence,
};

use preflight::{
    require_no_operator_registry, require_no_refinement_without_registry,
    require_score_only_context,
};

use crate::repair::RepairBatchBackend;

use super::{
    DecisionEvidenceBoundedSelector, LnsDecisionEvidenceContext, LnsLifecycleObserver, LnsOptions,
    LnsProblem, LnsReport, LnsRunError, NeighborhoodSelector, ValidatedLnsSearchConfig,
    orchestrator::{
        run_lns_with_decision_context, run_lns_with_observer,
        run_lns_with_phase_root_observer as run_phase_root, run_lns_with_predecision_context,
        run_with_operator_lifecycles,
    },
};

/// Runs ordinary push LNS while exposing each authoritative startup/restart
/// root once, after snapshot/fingerprint capture and before the first child.
///
/// Snapshot-unavailable and fingerprint-unavailable terminal phase reports
/// have no authoritative root and therefore produce no callback.
pub fn run_lns_with_phase_root_observer<P, S, B, O, R>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    observer: &mut O,
    phase_root_observer: &mut R,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P> + super::LnsPhaseRootActionDomain,
    B: RepairBatchBackend,
    O: LnsLifecycleObserver,
    R: super::LnsPhaseRootObserver<P>,
{
    let actions = selector
        .phase_root_configured_actions()
        .ok_or(super::PhaseRootObservationError::ActionProjectionUnavailable)
        .and_then(super::phase_root_observation::configured_action_entries)?;
    run_phase_root(
        problem,
        selector,
        backend,
        options,
        observer,
        phase_root_observer,
        actions,
    )
}

/// Runs ordinary LNS with leakage-safe predecision domains at every choice seam.
#[expect(
    clippy::too_many_arguments,
    reason = "runtime, evidence, and independent provider authorities remain explicit"
)]
pub fn run_lns_with_validated_config_and_predecision_evidence<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    config: ValidatedLnsSearchConfig,
    context: LnsDecisionEvidenceContext,
    providers: super::PredecisionProviderBundle<'_, P>,
    observer: &mut O,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
    O: LnsLifecycleObserver,
{
    context.validate()?;
    require_score_only_context(&context)?;
    let validated_id = config.sha256_hex();
    if context.effective_config_id != validated_id {
        return Err(LnsRunError::DecisionContextConfigMismatch {
            context_id: context.effective_config_id,
            validated_id,
        });
    }
    let evidence_policy = config.config().evidence;
    let options = config.into_lns_options()?;
    require_no_refinement_without_registry(&options)?;
    if options.exploration.startup_iterations > 0 || options.exploration.restart_iterations > 0 {
        return Err(LnsRunError::PredecisionExplorationUnsupported);
    }
    let capacity = super::decision_evidence::preflight_predecision_evidence_capacity::<P, S>(
        selector, &options,
    )?;
    let (mut runtime, authority, selection) =
        providers.bootstrap(problem, &context.run_id, &context.effective_config_id)?;
    let mut online = super::decision_evidence::OnlineDecisionObserver::new(
        observer,
        context,
        capacity,
        evidence_policy,
    );
    online.install_predecision_bootstrap(authority, selection);
    let mut report = run_lns_with_predecision_context(
        problem,
        selector,
        backend,
        options,
        &mut online,
        &mut runtime,
    )?;
    report.decision_stream = Some(online.finish()?);
    Ok(report)
}

/// Runs score-only evidence LNS with an atomically preflighted lifecycle registry bundle.
#[expect(
    clippy::too_many_arguments,
    reason = "registry and evidence authorities remain explicit"
)]
pub fn run_lns_with_decision_evidence_and_operators<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    context: LnsDecisionEvidenceContext,
    registries: &mut super::OperatorLifecycleRegistries<P>,
    observer: &mut O,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
    O: LnsLifecycleObserver,
{
    context.validate()?;
    require_score_only_context(&context)?;
    let bindings = registries.preflight(&options)?;
    let bindings_parts = bindings.into_parts();
    let resources = super::PreLnsResourceLimitsV1::derive(&options.pre_lns_operators)?;
    let capacity =
        super::decision_evidence::preflight_decision_evidence_capacity::<P, S>(selector, &options)?;
    let run_id = context.run_id.clone();
    let seed = options.budget.seed;
    let evidence_policy = super::LnsEvidencePolicyConfig::default();
    let (pre_lns_registry, refinement_registry) = registries.runtime_parts();
    let mut online = super::decision_evidence::OnlineDecisionObserver::new(
        observer,
        context,
        capacity,
        evidence_policy,
    );
    let mut pre_lns = super::pre_lns::PreLnsRuntime::new(
        pre_lns_registry,
        bindings_parts.0,
        seed,
        run_id,
        resources,
    );
    let mut refinement = super::operator_lifecycle::ProposalRefinementRuntime::new(
        refinement_registry,
        bindings_parts.1,
        seed,
        evidence_policy,
    );
    let mut report = run_with_operator_lifecycles(
        problem,
        selector,
        backend,
        options,
        &mut online,
        &mut pre_lns,
        &mut refinement,
    )?;
    report.decision_stream = Some(online.finish()?);
    Ok(report)
}

/// Runs deterministic LNS with a bounded repair backend.
pub fn run_lns<P, S, B>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: NeighborhoodSelector<P>,
    B: RepairBatchBackend,
{
    require_no_operator_registry(&options)?;
    let mut observer = super::lifecycle::NoopLnsLifecycleObserver;
    run_lns_with_observer(problem, selector, backend, options, &mut observer)
}

/// Runs evidence-aware LNS from the canonical validated configuration.
///
/// The selector proposal bound and all configured schedule maxima are combined
/// before domain inspection, mutation, RNG consumption, archive work, or
/// observer invocation. Admitted capacity is retained by the internal stream
/// authority and cannot fail because an actual run is only a dense prefix.
pub fn run_lns_with_validated_config_and_decision_evidence<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    config: ValidatedLnsSearchConfig,
    context: LnsDecisionEvidenceContext,
    observer: &mut O,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
    O: LnsLifecycleObserver,
{
    context.validate()?;
    require_score_only_context(&context)?;
    let evidence_policy = config.config().evidence;
    let options = config.into_lns_options()?;
    require_no_refinement_without_registry(&options)?;
    let capacity =
        super::decision_evidence::preflight_decision_evidence_capacity::<P, S>(selector, &options)?;
    run_lns_with_decision_capacity(
        problem,
        selector,
        backend,
        options,
        context,
        capacity,
        evidence_policy,
        observer,
    )
}

/// Runs deterministic LNS and attaches the single canonical decision stream.
///
/// Context validation happens before the ordinary observed frontdoor can
/// mutate domain state or consume RNG. Stream projection happens after search,
/// so deterministic-work counts and decisions cannot depend on evidence
/// allocation, serialization, or sink latency.
pub fn run_lns_with_decision_evidence<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    context: LnsDecisionEvidenceContext,
    observer: &mut O,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
    O: LnsLifecycleObserver,
{
    context.validate()?;
    require_score_only_context(&context)?;
    require_no_refinement_without_registry(&options)?;
    let capacity =
        super::decision_evidence::preflight_decision_evidence_capacity::<P, S>(selector, &options)?;
    run_lns_with_decision_capacity(
        problem,
        selector,
        backend,
        options,
        context,
        capacity,
        super::LnsEvidencePolicyConfig::default(),
        observer,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "frontdoor dependencies are explicit"
)]
fn run_lns_with_decision_capacity<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    context: LnsDecisionEvidenceContext,
    capacity: super::LnsDecisionEvidenceCapacity,
    evidence_policy: super::LnsEvidencePolicyConfig,
    observer: &mut O,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
    O: LnsLifecycleObserver,
{
    context.validate()?;
    let mut online = super::decision_evidence::OnlineDecisionObserver::new(
        observer,
        context,
        capacity,
        evidence_policy,
    );
    let mut report =
        run_lns_with_decision_context(problem, selector, backend, options, &mut online)?;
    report.decision_stream = Some(online.finish()?);
    Ok(report)
}
