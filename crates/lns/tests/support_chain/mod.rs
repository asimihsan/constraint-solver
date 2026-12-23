// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared fixture for the min-conflicts law suites: a problem that
//! *computes* its conflicts (no declared constraints) and regenerates
//! each variable's candidate menu from the current state.
//!
//! The fixture is a cell chain: values `0..values` per cell, a conflict
//! wherever adjacent cells hold equal values — computed by scanning the
//! state, entering through the evaluation type equation, never declared —
//! and a menu for each cell of every value *different from its left
//! neighbour's current value* (the first cell's menu is every value). The
//! menus are therefore state-dependent, and with a single-value alphabet
//! every non-first menu is empty.
//!
//! The law suites wrap this chain in narrower fixtures of their own (a
//! parity-restricted menu, a frozen menu, a widened vocabulary, a
//! duplicate-emitting menu, a counting menu); those live beside the laws
//! that need them, since each exists to make exactly one law falsifiable.

#![allow(
    clippy::definition_in_module_root,
    reason = "shared integration-test fixture roots expose one reusable helper API"
)]
#![allow(
    clippy::expect_used,
    reason = "law-test scaffolding fails loudly when it is itself invalid"
)]
#![allow(
    dead_code,
    reason = "each tests/*.rs binary compiles this module and uses its own subset"
)]
#![allow(
    clippy::redundant_pub_crate,
    reason = "`pub` here trips unreachable_pub in the test-binary root; \
              pub(crate) is the reachable maximum"
)]
#![allow(
    clippy::default_numeric_fallback,
    reason = "every literal's type is pinned by the u8 alphabet and u32 id \
              parameters; per-literal suffixes would only add noise to the \
              known-answer chains"
)]

use std::num::NonZeroU64;

use constraint_solver_lns::{
    CandidateFacts, CandidateValidationError, Conflict, ConflictEvaluation, ConflictSet,
    CountedWork, CountedWorkSpec, DestroyActionProblem, DestroySize, EvaluatedCandidateFacts,
    EvaluatedState, EvaluationContext, MinConflictsProblem, NoQuality, OrderedValues,
    PhaseExecution, PhaseFailure, PhaseWorkBudget, PhaseWorkBudgetComponents, Problem, VariableId,
};

mod work;
pub(crate) use work::{chain_min_conflicts_work, validate_submission};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ChainInventory {
    pub cells: u32,
    pub values: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ChainAction {
    pub destroy: DestroySize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ChainCandidate {
    pub assignments: Vec<(VariableId, u8)>,
}

pub(crate) fn budget(iterations: u64) -> NonZeroU64 {
    NonZeroU64::new(iterations).expect("test budgets are non-zero")
}

pub(crate) fn phase_budget(iterations: u64) -> PhaseWorkBudget<CountedWorkSpec> {
    let allowance = CountedWork(iterations.saturating_mul(64));
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: allowance,
        realization: allowance,
        repair_construction: allowance,
        backend: allowance,
        materialization: allowance,
        evaluation: allowance,
        validation: allowance,
    })
}

/// The computed-conflict fixture described in the module doc.
pub(crate) struct CellChain {
    cells: u32,
    values: u8,
    inventory: ChainInventory,
}

impl CellChain {
    /// A chain of `cells` slots over the alphabet `0..values`.
    pub(crate) const fn new(cells: u32, values: u8) -> Self {
        Self {
            cells,
            values,
            inventory: ChainInventory { cells, values },
        }
    }

    /// The chain's slot count — the conflict vocabulary a wrapping
    /// fixture widens or narrows.
    pub(crate) const fn cells(&self) -> u32 {
        self.cells
    }

    pub(crate) fn evaluate_state(&self, state: &[u8]) -> ConflictEvaluation<NoQuality> {
        let conflicts = state
            .windows(2)
            .enumerate()
            .filter(|(_, pair)| matches!(pair, [left, right] if left == right))
            .map(|(slot, _)| {
                let id = u32::try_from(slot).expect("fixture sizes fit u32");
                Conflict::new(vec![VariableId(id), VariableId(id + 1)])
            })
            .collect();
        ConflictEvaluation::new(ConflictSet::new(self.cells, conflicts), NoQuality)
    }
}

impl Problem for CellChain {
    type State = Vec<u8>;
    type Quality = NoQuality;
    type Evaluation = ConflictEvaluation<NoQuality>;
    type Inventory = ChainInventory;
    type StateKey = Vec<u8>;
    type Menu = Vec<ChainAction>;
    type ActionEvidence = ChainAction;
    type CandidateEvidence = ChainCandidate;
    type RequestAtom = ChainAction;
    type RealizedAtom = VariableId;
    type DecisionAtom = VariableId;
    type DecisionValue = u8;
    type RealizationValidationError = PhaseFailure;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &self.inventory
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, state: &EvaluatedState<Self>) -> Self::Menu {
        (1..=state.state().len())
            .filter_map(std::num::NonZeroUsize::new)
            .map(DestroySize::new)
            .map(|destroy| ChainAction { destroy })
            .collect()
    }

    fn requested_scope(&self, action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(*action)
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (Self::Evaluation, CountedWork) {
        (self.evaluate_state(state), CountedWork(1))
    }

    fn validate_candidate_submission(
        &self,
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        work::validate_submission::<Self>(current, facts.attempted().candidate(), state)
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        _candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), CountedWork, Self::FinalValidationError> {
        PhaseExecution::completed((), CountedWork(1))
    }
}

impl DestroyActionProblem for CellChain {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        action.destroy
    }
}

impl MinConflictsProblem for CellChain {
    type Value = u8;

    fn candidates(&self, state: &[u8], variable: VariableId, menu: &mut Vec<u8>) {
        let slot = usize::try_from(variable.0).expect("fixture sizes fit usize");
        let forbidden = slot.checked_sub(1).map(|left| state[left]);
        menu.extend((0..self.values).filter(|value| Some(*value) != forbidden));
    }

    fn conflicts_incident_to(
        &self,
        state: &[u8],
        variable: VariableId,
        _scope_values: &mut Vec<u8>,
    ) -> u32 {
        let slot = usize::try_from(variable.0).expect("fixture sizes fit usize");
        let mut incident = 0;
        if slot > 0 && state[slot - 1] == state[slot] {
            incident += 1;
        }
        if slot + 1 < state.len() && state[slot] == state[slot + 1] {
            incident += 1;
        }
        incident
    }

    fn candidate_evidence(
        &self,
        repaired: &[VariableId],
        state: &[Self::Value],
    ) -> Self::CandidateEvidence {
        ChainCandidate {
            assignments: repaired
                .iter()
                .map(|variable| {
                    let index = usize::try_from(variable.0).expect("fixture variable fits usize");
                    (*variable, state[index])
                })
                .collect(),
        }
    }

    work::chain_min_conflicts_work!();
}

/// A chain whose menus encode a policy orthogonal to conflicts: even
/// slots may hold only `{0, 2}`, odd slots only `{1}`. On an all-ones
/// chain the odd slots' only candidate conflicts on both sides while an
/// even value would be conflict-free — so any menu leak (a stale
/// candidate from another slot's menu) is strictly conflict-better and
/// WINS the argmin, making the leak visible in the output instead of
/// being silently filtered away by the ranking.
pub(crate) struct ParityChain(CellChain);

impl ParityChain {
    pub(crate) fn new(cells: u32) -> Self {
        Self(CellChain::new(cells, 3))
    }
}

impl Problem for ParityChain {
    type State = Vec<u8>;
    type Quality = NoQuality;
    type Evaluation = ConflictEvaluation<NoQuality>;
    type Inventory = ChainInventory;
    type StateKey = Vec<u8>;
    type Menu = Vec<ChainAction>;
    type ActionEvidence = ChainAction;
    type CandidateEvidence = ChainCandidate;
    type RequestAtom = ChainAction;
    type RealizedAtom = VariableId;
    type DecisionAtom = VariableId;
    type DecisionValue = u8;
    type RealizationValidationError = PhaseFailure;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        self.0.inventory()
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, state: &EvaluatedState<Self>) -> Self::Menu {
        (1..=state.state().len())
            .filter_map(std::num::NonZeroUsize::new)
            .map(DestroySize::new)
            .map(|destroy| ChainAction { destroy })
            .collect()
    }

    fn requested_scope(&self, action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(*action)
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (Self::Evaluation, CountedWork) {
        (self.0.evaluate_state(state), CountedWork(1))
    }

    fn validate_candidate_submission(
        &self,
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        work::validate_submission::<Self>(current, facts.attempted().candidate(), state)
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        _candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), CountedWork, Self::FinalValidationError> {
        PhaseExecution::completed((), CountedWork(1))
    }
}

impl DestroyActionProblem for ParityChain {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        action.destroy
    }
}

impl MinConflictsProblem for ParityChain {
    type Value = u8;

    fn candidates(&self, _state: &[u8], variable: VariableId, menu: &mut Vec<u8>) {
        if variable.0.is_multiple_of(2) {
            menu.extend([0, 2]);
        } else {
            menu.push(1);
        }
    }

    fn conflicts_incident_to(
        &self,
        state: &[u8],
        variable: VariableId,
        scope_values: &mut Vec<u8>,
    ) -> u32 {
        self.0.conflicts_incident_to(state, variable, scope_values)
    }

    fn candidate_evidence(
        &self,
        repaired: &[VariableId],
        state: &[Self::Value],
    ) -> Self::CandidateEvidence {
        self.0.candidate_evidence(repaired, state)
    }

    work::chain_min_conflicts_work!();
}
