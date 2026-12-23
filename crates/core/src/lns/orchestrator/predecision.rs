// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Ordinary predecision runtime entry and selector seam.

use super::{
    LnsProblem, LnsRunError, ObjectiveRuntimeAuthority, RunAuthorities,
    run_lns_with_optional_context,
};
use crate::{
    DecisionEvidenceBoundedSelector, LnsLifecycleObserver, LnsOptions, LnsReport,
    OperatorSelectionAttemptResult, RepairBatchBackend,
};

pub(in crate::lns) fn run_lns_with_predecision_context<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    observer: &mut O,
    predecision_runtime: &mut crate::lns::PredecisionOnlineRuntime<'_, P>,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
    O: LnsLifecycleObserver,
{
    let mut objective_authority = ObjectiveRuntimeAuthority::disabled();
    run_lns_with_optional_context(
        problem,
        selector,
        backend,
        options,
        observer,
        RunAuthorities {
            has_decision_context: true,
            objective: &mut objective_authority,
            pre_lns: None,
            refinement: None,
            predecision: Some(predecision_runtime),
            phase_root: None,
        },
    )
}

pub(super) fn select_ordinary<P, S, O>(
    problem: &P,
    selector: &mut S,
    iteration: u64,
    seed: u64,
    observer: &mut O,
    runtime: &mut crate::lns::PredecisionOnlineRuntime<'_, P>,
) -> Result<OperatorSelectionAttemptResult, LnsRunError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P>,
    O: LnsLifecycleObserver,
{
    let eligibility = runtime.begin_ordinary_step(problem, selector, iteration, observer)?;
    let mut hook = |hook_problem: &P,
                    action: &crate::LnsOperatorAction,
                    occurrence: &crate::OperatorSelectionVisitOccurrence| {
        runtime.neighborhood_attempt(hook_problem, action, occurrence, observer)
    };
    let result = selector.select_with_predecision_evidence(
        problem,
        iteration,
        seed,
        eligibility,
        &mut hook,
    )?;
    runtime.finish_selection(&result)?;
    Ok(result)
}
