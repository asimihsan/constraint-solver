// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS memory mode-gating contract tests.

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use std::{cell::Cell, rc::Rc};

use constraint_solver_core::{
    CpAssignment, EntityId, LnsOptions, LnsProblem, Neighborhood, NeighborhoodSelector,
    RepairAssignment, RepairBackend, RepairBatch, RepairBatchBackend, RepairCapabilities,
    RepairEvidence, RepairResult, RepairSubproblem, StateFingerprint, TabuKey, run_lns,
};

const FOCUS: &str = "entity:focus";

#[derive(Clone, Debug)]
struct HookCounters {
    fingerprints: Rc<Cell<u64>>,
    tabu_keys: Rc<Cell<u64>>,
}

impl HookCounters {
    fn new() -> Self {
        Self {
            fingerprints: Rc::new(Cell::new(0)),
            tabu_keys: Rc::new(Cell::new(0)),
        }
    }

    fn fingerprint_calls(&self) -> u64 {
        self.fingerprints.get()
    }

    fn tabu_key_calls(&self) -> u64 {
        self.tabu_keys.get()
    }
}

#[derive(Clone, Debug)]
struct CountingProblem {
    focus: i64,
    counters: HookCounters,
}

impl CountingProblem {
    const fn new(counters: HookCounters) -> Self {
        Self { focus: 2, counters }
    }
}

impl LnsProblem for CountingProblem {
    type RepairUndo = i64;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "lns-memory-gates"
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
        self.counters
            .fingerprints
            .set(self.counters.fingerprint_calls().saturating_add(1));
        Some(StateFingerprint::new(format!("focus:{}", self.focus)))
    }

    fn repair_tabu_keys(
        &self,
        _neighborhood: &Neighborhood,
        _assignment: &RepairAssignment,
    ) -> Vec<TabuKey> {
        self.counters
            .tabu_keys
            .set(self.counters.tabu_key_calls().saturating_add(1));
        vec![TabuKey::Entity(EntityId::from(FOCUS))]
    }
}

#[derive(Clone, Debug, Default)]
struct SingleSelector {
    emitted: bool,
}

impl NeighborhoodSelector<CountingProblem> for SingleSelector {
    fn select(
        &mut self,
        _problem: &CountingProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        if self.emitted {
            return None;
        }
        self.emitted = true;
        Some(Neighborhood::new("single", vec![EntityId::from(FOCUS)]))
    }
}

#[derive(Clone, Debug, Default)]
struct SingleBackend;

impl RepairBackend for SingleBackend {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        constraint_solver_model::BackendSlot::new(28)
    }
    fn backend_name(&self) -> &'static str {
        "single-backend"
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

    fn repair(&self, _subproblem: &RepairSubproblem) -> RepairResult {
        let mut assignment = CpAssignment::default();
        assignment.insert(EntityId::from(FOCUS), 1);
        RepairResult::Repaired {
            evidence: Vec::<RepairEvidence>::new(),
            assignment: RepairAssignment::FiniteDomain(assignment),
            score_estimate: Some(normalized_score(1, 0).score),
        }
    }
}

impl RepairBatchBackend for SingleBackend {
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

#[test]
fn disabled_memory_does_not_call_domain_memory_hooks() {
    let counters = HookCounters::new();
    let mut problem = CountingProblem::new(counters.clone());
    let mut selector = SingleSelector::default();

    let _report = run_lns(
        &mut problem,
        &mut selector,
        &SingleBackend,
        LnsOptions::synthetic(13, 1),
    );

    assert_eq!(counters.fingerprint_calls(), 0);
    assert_eq!(counters.tabu_key_calls(), 0);
}

#[test]
fn repeat_only_memory_skips_tabu_key_hook() {
    let counters = HookCounters::new();
    let mut problem = CountingProblem::new(counters.clone());
    let mut selector = SingleSelector::default();

    let _report = run_lns(
        &mut problem,
        &mut selector,
        &SingleBackend,
        LnsOptions::synthetic(13, 1).with_repeat_window(4),
    );

    assert_eq!(counters.fingerprint_calls(), 3);
    assert_eq!(counters.tabu_key_calls(), 0);
}

#[test]
fn tabu_only_memory_skips_fingerprint_hook() {
    let counters = HookCounters::new();
    let mut problem = CountingProblem::new(counters.clone());
    let mut selector = SingleSelector::default();

    let _report = run_lns(
        &mut problem,
        &mut selector,
        &SingleBackend,
        LnsOptions::synthetic(13, 1).with_tabu_tenure(4),
    );

    assert_eq!(counters.fingerprint_calls(), 0);
    assert_eq!(counters.tabu_key_calls(), 1);
}
