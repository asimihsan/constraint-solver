// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS operator-selection exploration tests.

#![expect(
    clippy::expect_used,
    reason = "test fixtures should fail loudly and keep structural assertions dense"
)]

use constraint_solver_core::{
    DestroyOperatorKind, EntityId, LnsOperatorAction, LnsOperatorSelector, Neighborhood,
    NeighborhoodSelector, OperatorSelectionEvidence, OperatorSelectionPolicyKind,
    OperatorSelectionSlot, RepairMode,
};

const FOCUS: &str = "entity:focus";

#[derive(Clone, Debug, Eq, PartialEq)]
struct SelectorToy;

#[derive(Clone, Debug, Eq, PartialEq)]
struct NamedSelector {
    name: &'static str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct EmptySelector;

impl NamedSelector {
    const fn new(name: &'static str) -> Self {
        Self { name }
    }
}

impl NeighborhoodSelector<SelectorToy> for NamedSelector {
    fn selector_id(&self) -> &str {
        self.name
    }

    fn select(
        &mut self,
        _problem: &SelectorToy,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        Some(Neighborhood::new(self.name, vec![EntityId::from(FOCUS)]))
    }
}

impl NeighborhoodSelector<SelectorToy> for EmptySelector {
    fn selector_id(&self) -> &str {
        "empty"
    }

    fn select(
        &mut self,
        _problem: &SelectorToy,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        None
    }
}

#[test]
fn portfolio_sweep_returns_all_registered_operators_without_rng() {
    let problem = SelectorToy;
    let mut selector = selector();

    let sweep = selector
        .exploration_sweep(&problem, 0, 7, 1)
        .expect("portfolio sweep should return eligible neighborhoods");

    assert_eq!(sweep.len(), 2);
    assert_portfolio_sweep_selection(&operator_evidence(&sweep[0]), "op:a", 0);
    assert_portfolio_sweep_selection(&operator_evidence(&sweep[1]), "op:b", 1);
}

#[test]
fn portfolio_sweep_distinguishes_no_eligible_from_unsupported() {
    let problem = SelectorToy;
    let mut selector = LnsOperatorSelector::segmented_roulette("portfolio")
        .with_slot(
            OperatorSelectionSlot::new(action("op:empty"), EmptySelector)
                .expect("empty slot should be valid"),
        )
        .expect("selector should accept empty slot");

    let sweep = selector
        .exploration_sweep(&problem, 0, 7, 1)
        .expect("operator selector supports portfolio sweep");

    assert!(
        sweep.is_empty(),
        "no eligible operator should be reported as an empty supported sweep"
    );
}

#[test]
fn portfolio_sweep_does_not_reset_steady_state_policy() {
    let problem = SelectorToy;
    let mut selector = selector();

    let _first_sweep: Option<Vec<Neighborhood>> = selector.exploration_sweep(&problem, 0, 7, 1);
    let _second_sweep: Option<Vec<Neighborhood>> = selector.exploration_sweep(&problem, 0, 7, 1);
    let steady_state = selected_operator_evidence(&mut selector, &problem, 0);

    assert_eq!(
        steady_state.policy,
        OperatorSelectionPolicyKind::SegmentedRoulette
    );
    assert!(
        steady_state.rng.is_some(),
        "steady-state segmented roulette should keep RNG evidence"
    );
}

#[test]
fn portfolio_sweep_rounds_repeat_deterministic_registration_order() {
    let problem = SelectorToy;
    let mut selector = selector();

    let sweep = selector
        .exploration_sweep(&problem, 0, 7, 2)
        .expect("portfolio sweep should return two deterministic rounds");

    let selected = sweep
        .iter()
        .map(|neighborhood| {
            operator_evidence(neighborhood)
                .selected_action
                .operator_id
                .as_str()
                .to_owned()
        })
        .collect::<Vec<_>>();
    assert_eq!(selected, vec!["op:a", "op:b", "op:a", "op:b"]);
}

fn selector() -> LnsOperatorSelector<SelectorToy> {
    LnsOperatorSelector::segmented_roulette("portfolio")
        .with_slot(slot("op:a", "a"))
        .expect("first slot should be valid")
        .with_slot(slot("op:b", "b"))
        .expect("second slot should be valid")
}

fn slot(action_id: &'static str, neighborhood: &'static str) -> OperatorSelectionSlot<SelectorToy> {
    OperatorSelectionSlot::new(action(action_id), NamedSelector::new(neighborhood))
        .expect("slot should be valid")
}

fn action(action_id: &'static str) -> LnsOperatorAction {
    let mut action = LnsOperatorAction::new(action_id, DestroyOperatorKind::selector(action_id));
    action.repair_mode = Some(RepairMode::LocalOptimalityProof);
    action
}

fn selected_operator_evidence(
    selector: &mut LnsOperatorSelector<SelectorToy>,
    problem: &SelectorToy,
    iteration: u64,
) -> OperatorSelectionEvidence {
    selector
        .select(problem, iteration, 7)
        .expect("selector should choose a neighborhood")
        .operator_selection
        .expect("operator evidence should be attached")
}

fn operator_evidence(neighborhood: &Neighborhood) -> OperatorSelectionEvidence {
    neighborhood
        .operator_selection
        .clone()
        .expect("operator evidence should be attached")
}

fn assert_portfolio_sweep_selection(
    evidence: &OperatorSelectionEvidence,
    action_id: &str,
    selected_record_index: u64,
) {
    assert_eq!(
        evidence.selected_action.operator_id.as_str(),
        action_id,
        "portfolio sweep should preserve deterministic operator order"
    );
    assert_eq!(
        evidence.policy,
        OperatorSelectionPolicyKind::PortfolioSweep,
        "portfolio sweep evidence should identify the sweep policy"
    );
    assert_eq!(
        evidence.selected_record_index, selected_record_index,
        "portfolio sweep should report the selected slot index"
    );
    assert_eq!(
        evidence.rng, None,
        "portfolio sweep should not consume steady-state RNG evidence"
    );
    assert_eq!(
        evidence.eligible_count, 2,
        "portfolio sweep should count eligible operators"
    );
    assert_eq!(
        evidence.ineligible_count, 0,
        "portfolio sweep should report no ineligible operators in this fixture"
    );
}
