// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared fixtures for the variable-selection domain laws.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding normalizes generated values before construction"
)]
#![allow(
    clippy::redundant_pub_crate,
    reason = "the private module is path-included by separate integration-test crates"
)]
#![allow(
    dead_code,
    reason = "each integration-test crate uses a different subset of the fixture"
)]

use std::cell::Cell;

use constraint_solver_lns::work::{
    CountedBackend, CountedEvaluation, CountedMaterialization, CountedRepairConstruction,
    CountedSelection, CountedValidation, PhaseSpec, RealizationSlot, WorkSpec,
};
use constraint_solver_lns::{
    CandidateFacts, CandidateValidationError, CountedWork, DestroyActionProblem, DestroySize,
    EvaluatedCandidateFacts, EvaluatedState, EvaluationContext, FeasibilityFirstScore,
    LegalDomainTooSmall, LegalVariables, NoQuality, OrderedValues, PhaseExecution, PhaseFailure,
    Problem, ScoredRealizationEvidence, ScoredResolverWork, ScoredSelectionFailure, SelectFreed,
    VariableId, VariableSelectionDomain, ViolationCount,
};

pub(crate) type CountingScoredEvidence =
    ScoredRealizationEvidence<u64, u64, ScoredResolverWork, &'static str, &'static str>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CountingScoredUsed(CountingScoredEvidence);

impl CountingScoredUsed {
    pub(crate) const fn new(evidence: CountingScoredEvidence) -> Self {
        Self(evidence)
    }

    pub(crate) const fn evidence(&self) -> &CountingScoredEvidence {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CountingScoredAllowance {
    projection: u64,
    scorer: u64,
    inspected_rows: usize,
}

impl CountingScoredAllowance {
    pub(crate) const fn new(projection: u64, scorer: u64, inspected_rows: usize) -> Self {
        Self {
            projection,
            scorer,
            inspected_rows,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CountingScoredAccountingError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CountingScoredRealization;

impl PhaseSpec<RealizationSlot> for CountingScoredRealization {
    type Allowance = CountingScoredAllowance;
    type Used = CountingScoredUsed;
    type Failure = ScoredSelectionFailure<&'static str>;
    type AccountingError = CountingScoredAccountingError;
    type Precondition = LegalDomainTooSmall;

    fn checked_remaining(
        allowance: &Self::Allowance,
        used: &Self::Used,
    ) -> Result<Self::Allowance, Self::AccountingError> {
        let work = used.0.work();
        (|| {
            Some(CountingScoredAllowance {
                projection: allowance.projection.checked_sub(work.projection)?,
                scorer: allowance.scorer.checked_sub(work.scorer)?,
                inspected_rows: allowance
                    .inspected_rows
                    .checked_sub(work.resolver.inspected_rows)?,
            })
        })()
        .ok_or(CountingScoredAccountingError)
    }

    fn allowance_exhausted(allowance: &Self::Allowance) -> bool {
        allowance.projection == 0 || allowance.scorer == 0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CountingScoredWorkSpec;

impl WorkSpec for CountingScoredWorkSpec {
    type Selection = CountedSelection;
    type Realization = CountingScoredRealization;
    type RepairConstruction = CountedRepairConstruction;
    type Backend = CountedBackend;
    type Materialization = CountedMaterialization;
    type Evaluation = CountedEvaluation;
    type Validation = CountedValidation;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CountingState {
    legal: Vec<VariableId>,
    bound: usize,
}

impl CountingState {
    pub(crate) fn new(legal: Vec<VariableId>, bound: usize) -> Self {
        Self { legal, bound }
    }
}

pub(crate) struct CountingProblem {
    enumerations: Cell<u64>,
}

impl CountingProblem {
    pub(crate) fn new() -> Self {
        Self {
            enumerations: Cell::new(0),
        }
    }

    pub(crate) fn enumeration_count(&self) -> u64 {
        self.enumerations.get()
    }
}

impl Problem for CountingProblem {
    type State = CountingState;
    type Quality = NoQuality;
    type Evaluation = FeasibilityFirstScore<NoQuality>;
    type Inventory = ();
    type StateKey = CountingState;
    type Menu = Vec<DestroySize>;
    type ActionEvidence = DestroySize;
    type CandidateEvidence = ();
    type RequestAtom = ();
    type RealizedAtom = ();
    type DecisionAtom = ();
    type DecisionValue = u8;
    type RealizationValidationError = ();
    type FinalValidationError = PhaseFailure;
    type Work = CountingScoredWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &()
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, state: &EvaluatedState<Self>) -> Self::Menu {
        let maximum = state
            .state()
            .bound
            .max(state.state().legal.len().saturating_add(1));
        (1..=maximum)
            .filter_map(std::num::NonZeroUsize::new)
            .map(DestroySize::new)
            .collect()
    }

    fn requested_scope(&self, _action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(())
    }

    fn evaluate_with_work(
        &self,
        _state: &Self::State,
        _context: EvaluationContext,
    ) -> (Self::Evaluation, CountedWork) {
        (
            FeasibilityFirstScore::new(ViolationCount::new(0), NoQuality),
            CountedWork(1),
        )
    }

    fn validate_candidate_submission(
        &self,
        _current: &EvaluatedState<Self>,
        _facts: &CandidateFacts<Self>,
        _state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        Ok(())
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        _candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), CountedWork, Self::FinalValidationError> {
        PhaseExecution::completed((), CountedWork(1))
    }
}

impl DestroyActionProblem for CountingProblem {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        *action
    }
}

impl VariableSelectionDomain for CountingProblem {
    fn legal_variables(&self, current: &EvaluatedState<Self>, out: &mut Vec<VariableId>) -> usize {
        self.enumerations
            .set(self.enumerations.get().saturating_add(1));
        out.extend_from_slice(&current.state().legal);
        current.state().bound
    }
}

pub(crate) struct ScriptedSelector {
    selected: Vec<VariableId>,
}

impl ScriptedSelector {
    pub(crate) fn new(selected: Vec<VariableId>) -> Self {
        Self { selected }
    }
}

impl SelectFreed<CountingProblem> for ScriptedSelector {
    type Workspace = ();

    fn select(
        &self,
        _problem: &CountingProblem,
        _current: &EvaluatedState<CountingProblem>,
        _legal: LegalVariables<'_>,
        _destroy: constraint_solver_lns::DestroySize,
        _rng: &mut constraint_solver_lns::DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        assert!(selected.is_empty(), "selector output must start empty");
        selected.extend_from_slice(&self.selected);
    }
}

/// Capacity and semantic state survive both directions of domain-size change.
pub(crate) fn domain_history(mode_tag: u8) -> (CountingState, CountingState, VariableId) {
    match mode_tag.rem_euclid(4) {
        0 => (
            CountingState::new((0_u32..16).step_by(2).map(VariableId).collect(), 16),
            CountingState::new((0_u32..64).map(VariableId).collect(), 64),
            VariableId(63),
        ),
        1 => (
            CountingState::new((0_u32..16).step_by(2).map(VariableId).collect(), 512),
            CountingState::new(
                (0_u32..64)
                    .map(|id| VariableId(id.saturating_mul(8)))
                    .collect(),
                512,
            ),
            VariableId(504),
        ),
        2 => (
            CountingState::new((0_u32..33).map(VariableId).collect(), 64),
            CountingState::new(
                (0_u32..64)
                    .map(|id| VariableId(id.saturating_mul(8)))
                    .collect(),
                512,
            ),
            VariableId(504),
        ),
        _ => (
            CountingState::new(
                (0_u32..33)
                    .map(|id| VariableId(id.saturating_mul(8)))
                    .collect(),
                512,
            ),
            CountingState::new((0_u32..64).map(VariableId).collect(), 64),
            VariableId(63),
        ),
    }
}
