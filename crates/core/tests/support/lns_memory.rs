// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![expect(
    unreachable_pub,
    reason = "shared integration-test support is imported by sibling test crates"
)]

#[path = "normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    CpAssignment, EntityId, LnsProblem, MoveKey, Neighborhood, NeighborhoodSelector,
    RepairAssignment, RepairBackend, RepairBatch, RepairBatchBackend, RepairCapabilities,
    RepairEvidence, RepairResult, RepairSubproblem, StateFingerprint, TabuKey,
};

pub const FOCUS: &str = "entity:focus";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TabuMode {
    None,
    Entity,
    MoveByValue,
    StateByValue,
}

const _: [TabuMode; 4] = [
    TabuMode::None,
    TabuMode::Entity,
    TabuMode::MoveByValue,
    TabuMode::StateByValue,
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MemoryProblem {
    focus: i64,
    tabu_mode: TabuMode,
}

impl MemoryProblem {
    pub const fn new(focus: i64, tabu_mode: TabuMode) -> Self {
        Self { focus, tabu_mode }
    }

    pub const fn focus(&self) -> i64 {
        self.focus
    }
}

impl LnsProblem for MemoryProblem {
    type RepairUndo = i64;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "lns-memory-toy"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        normalized_score(self.focus.abs(), 0)
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        let assignment = context.assignment;
        let undo = self.focus;
        let RepairAssignment::FiniteDomain(repair_assignment) = assignment else {
            return undo;
        };
        if let Some(value) = repair_assignment.get(FOCUS) {
            self.focus = value;
        }
        undo
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.focus = undo;
    }

    fn state_fingerprint(&self) -> Option<StateFingerprint> {
        Some(fingerprint_for_value(self.focus))
    }

    fn repair_tabu_keys(
        &self,
        _neighborhood: &Neighborhood,
        assignment: &RepairAssignment,
    ) -> Vec<TabuKey> {
        match self.tabu_mode {
            TabuMode::None => Vec::new(),
            TabuMode::Entity => vec![TabuKey::Entity(EntityId::from(FOCUS))],
            TabuMode::MoveByValue => assignment.focus_value().map(move_key).into_iter().collect(),
            TabuMode::StateByValue => assignment
                .focus_value()
                .map(|value| TabuKey::State(fingerprint_for_value(value)))
                .into_iter()
                .collect(),
        }
    }
}

trait FocusAssignment {
    fn focus_value(&self) -> Option<i64>;
}

impl FocusAssignment for RepairAssignment {
    fn focus_value(&self) -> Option<i64> {
        let Self::FiniteDomain(assignment) = self else {
            return None;
        };
        assignment.get(FOCUS)
    }
}

pub fn fingerprint_for_value(value: i64) -> StateFingerprint {
    StateFingerprint::new(format!("focus:{value}"))
}

pub fn move_key(value: i64) -> TabuKey {
    TabuKey::Move(MoveKey::new(format!("focus:{value}")))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValueSelector {
    values: Vec<i64>,
    next_index: usize,
}

impl ValueSelector {
    pub const fn new(values: Vec<i64>) -> Self {
        Self {
            values,
            next_index: 0,
        }
    }
}

impl NeighborhoodSelector<MemoryProblem> for ValueSelector {
    fn selector_id(&self) -> &str {
        "value-selector"
    }

    fn select(
        &mut self,
        _problem: &MemoryProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        let value = *self.values.get(self.next_index)?;
        self.next_index += 1;
        Some(
            Neighborhood::new(format!("value:{value}"), vec![EntityId::from(FOCUS)])
                .with_reason("scripted value repair"),
        )
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ValueBackend;

impl RepairBackend for ValueBackend {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        constraint_solver_model::BackendSlot::new(30)
    }
    fn backend_name(&self) -> &'static str {
        "value-backend"
    }

    fn capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            finite_domain_variables: true,
            hard_constraints: true,
            weighted_objective: true,
            evidence: true,
            deterministic_limits: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair(&self, subproblem: &RepairSubproblem) -> RepairResult {
        let value = value_from_neighborhood(&subproblem.name);
        let mut assignment = CpAssignment::default();
        assignment.insert(EntityId::from(FOCUS), value);
        RepairResult::Repaired {
            evidence: vec![RepairEvidence::backend_diagnostic(format!(
                "value-repair:{value}"
            ))],
            assignment: RepairAssignment::FiniteDomain(assignment),
            score_estimate: Some(normalized_score(value.abs(), 0).score),
        }
    }
}

impl RepairBatchBackend for ValueBackend {
    fn batch_backend_name(&self) -> &'static str {
        self.backend_name()
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        self.capabilities()
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        RepairBatch::from_repair_result(self.backend_name(), subproblem, self.repair(subproblem))
    }
}

fn value_from_neighborhood(name: &str) -> i64 {
    assert!(
        name.starts_with("value:"),
        "expected value neighborhood name, got {name}"
    );
    let value = name.strip_prefix("value:").unwrap_or("0");
    let parsed = value.parse::<i64>();
    assert!(
        parsed.is_ok(),
        "expected integer value neighborhood name, got {name}"
    );
    parsed.unwrap_or(0)
}
