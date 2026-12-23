// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Registry-bundle orchestration entrypoints.

use crate::{LnsLifecycleObserver, LnsOptions, LnsReport, repair::RepairBatchBackend};

use super::{
    LnsProblem, LnsRunError, ObjectiveRuntimeAuthority, RunAuthorities,
    run_lns_with_optional_context,
};

#[expect(
    clippy::too_many_arguments,
    reason = "both lifecycle runtimes stay explicit"
)]
pub(in crate::lns) fn run_with_operator_lifecycles<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    observer: &mut O,
    pre_lns: &mut crate::lns::pre_lns::PreLnsRuntime<'_, P>,
    refinement: &mut crate::lns::operator_lifecycle::ProposalRefinementRuntime<'_, P>,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: crate::DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
    O: LnsLifecycleObserver,
{
    let mut objective = ObjectiveRuntimeAuthority::disabled();
    run_lns_with_optional_context(
        problem,
        selector,
        backend,
        options,
        observer,
        RunAuthorities {
            has_decision_context: true,
            objective: &mut objective,
            pre_lns: Some(pre_lns),
            refinement: Some(refinement),
            predecision: None,
            phase_root: None,
        },
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "both lifecycle and objective authorities stay explicit"
)]
pub(in crate::lns) fn run_with_objective_and_operator_lifecycles<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    observer: &mut O,
    objective: &mut ObjectiveRuntimeAuthority<'_, P>,
    pre_lns: &mut crate::lns::pre_lns::PreLnsRuntime<'_, P>,
    refinement: &mut crate::lns::operator_lifecycle::ProposalRefinementRuntime<'_, P>,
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
            objective,
            pre_lns: Some(pre_lns),
            refinement: Some(refinement),
            predecision: None,
            phase_root: None,
        },
    )
}
