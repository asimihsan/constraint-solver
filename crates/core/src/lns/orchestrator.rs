// Copyright 2025 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Deterministic LNS orchestration.

#[path = "orchestrator/error.rs"]
mod error;
#[path = "orchestrator/iteration.rs"]
mod iteration;
#[path = "orchestrator/objective.rs"]
mod objective;
#[path = "orchestrator/operator_lifecycles.rs"]
mod operator_lifecycles;
#[path = "orchestrator/predecision.rs"]
mod predecision;
#[path = "orchestrator/run.rs"]
mod run;
#[path = "orchestrator/selection.rs"]
mod selection;
#[path = "orchestrator/state_origin.rs"]
mod state_origin;

use crate::repair::RepairBatchBackend;

use super::{
    LnsLifecycleObserver, LnsOptions, LnsReport, NeighborhoodSelector,
    objective_evidence::ObjectiveRuntimeAuthority,
    phase_root_observation::{LnsPhaseRootObserver, PhaseRootObservationRuntime},
};
pub use error::{LnsRunError, LnsStateOriginTransition};
pub(super) use iteration::run_iteration;
pub(in crate::lns) use objective::{
    run_lns_with_decision_and_objective_context,
    run_lns_with_decision_objective_and_phase_root_context,
};
pub(in crate::lns) use operator_lifecycles::{
    run_with_objective_and_operator_lifecycles, run_with_operator_lifecycles,
};
pub(in crate::lns) use predecision::run_lns_with_predecision_context;
pub(super) use run::run_lns_with_optional_context;
use selection::OrdinarySelector;
pub(super) use selection::with_selector_identity;

pub(super) use super::application::LnsProblem;

/// Named internal authorities that may accompany one ordinary push run.
pub(in crate::lns) struct RunAuthorities<
    'run,
    'objective,
    'pre_lns,
    'refinement,
    'predecision,
    'phase_observer,
    'phase_actions,
    P: LnsProblem,
> {
    pub has_decision_context: bool,
    pub objective: &'run mut ObjectiveRuntimeAuthority<'objective, P>,
    pub pre_lns: Option<&'run mut super::pre_lns::PreLnsRuntime<'pre_lns, P>>,
    pub refinement:
        Option<&'run mut super::operator_lifecycle::ProposalRefinementRuntime<'refinement, P>>,
    pub predecision: Option<&'run mut super::PredecisionOnlineRuntime<'predecision, P>>,
    pub phase_root:
        Option<&'run mut PhaseRootObservationRuntime<'phase_observer, 'phase_actions, P>>,
}

/// Runs deterministic LNS while reporting authoritative lifecycle transitions.
pub fn run_lns_with_observer<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    observer: &mut O,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: NeighborhoodSelector<P>,
    B: RepairBatchBackend,
    O: LnsLifecycleObserver,
{
    let mut ordinary = OrdinarySelector::new(selector);
    let mut objective_authority = ObjectiveRuntimeAuthority::disabled();
    run_lns_with_optional_context(
        problem,
        &mut ordinary,
        backend,
        options,
        observer,
        RunAuthorities {
            has_decision_context: false,
            objective: &mut objective_authority,
            pre_lns: None,
            refinement: None,
            predecision: None,
            phase_root: None,
        },
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "ordinary push authority and the independent phase observer stay explicit"
)]
pub(in crate::lns) fn run_lns_with_phase_root_observer<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    observer: &mut O,
    phase_root_observer: &mut dyn LnsPhaseRootObserver<P>,
    configured_actions: Vec<super::LnsPhaseRootActionEntry>,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: super::DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
    O: LnsLifecycleObserver,
{
    let mut ordinary = OrdinarySelector::new(selector);
    let mut objective_authority = ObjectiveRuntimeAuthority::disabled();
    let mut phase_root_runtime =
        PhaseRootObservationRuntime::new(phase_root_observer, &configured_actions);
    run_lns_with_optional_context(
        problem,
        &mut ordinary,
        backend,
        options,
        observer,
        RunAuthorities {
            has_decision_context: false,
            objective: &mut objective_authority,
            pre_lns: None,
            refinement: None,
            predecision: None,
            phase_root: Some(&mut phase_root_runtime),
        },
    )
}

pub(in crate::lns) fn run_lns_with_decision_context<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    options: LnsOptions,
    observer: &mut O,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: super::DecisionEvidenceBoundedSelector<P>,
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
            predecision: None,
            phase_root: None,
        },
    )
}
