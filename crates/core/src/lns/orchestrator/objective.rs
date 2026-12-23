// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Objective-aware orchestration entrypoint.

use crate::{
    LnsLifecycleObserver, LnsOptions, LnsReport,
    lns::{
        LnsRunError,
        objective_evidence::ObjectiveRuntimeAuthority,
        orchestrator::{LnsProblem, RunAuthorities, run_lns_with_optional_context},
        phase_root_observation::PhaseRootObservationRuntime,
    },
    repair::RepairBatchBackend,
};

pub(in crate::lns) fn run_lns_with_decision_and_objective_context<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    observer: &mut O,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: crate::DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
    O: LnsLifecycleObserver,
{
    run_lns_with_optional_context(
        problem,
        selector,
        backend,
        options,
        observer,
        RunAuthorities {
            has_decision_context: true,
            objective: objective_authority,
            pre_lns: None,
            refinement: None,
            predecision: None,
            phase_root: None,
        },
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "objective and phase-root authorities remain explicit"
)]
pub(in crate::lns) fn run_lns_with_decision_objective_and_phase_root_context<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    observer: &mut O,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
    phase_root_observer: &mut dyn crate::LnsPhaseRootObserver<P>,
    configured_actions: &[crate::LnsPhaseRootActionEntry],
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: crate::DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
    O: LnsLifecycleObserver,
{
    let mut phase_root_runtime =
        PhaseRootObservationRuntime::new(phase_root_observer, configured_actions);
    run_lns_with_optional_context(
        problem,
        selector,
        backend,
        options,
        observer,
        RunAuthorities {
            has_decision_context: true,
            objective: objective_authority,
            pre_lns: None,
            refinement: None,
            predecision: None,
            phase_root: Some(&mut phase_root_runtime),
        },
    )
}
