// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS exploration repeat-attempt integration tests.

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    CpAssignment, DestroyOperatorKind, EntityId, LnsExplorationConfig, LnsExplorationPhaseKind,
    LnsExplorationSequenceStepKey, LnsOperatorAction, LnsOperatorSelector, LnsOptions, LnsProblem,
    MoveKey, Neighborhood, NeighborhoodSelector, OperatorSelectionSlot, RepairAssignment,
    RepairBatch, RepairBatchBackend, RepairCapabilities, RepairMode, RepairResult,
    RepairSubproblem, StateFingerprint, TabuKey,
    lns::{LnsArchiveOptions, LnsArchiveSelectionPolicy},
    run_lns,
};

const FOCUS: &str = "entity:focus";

#[derive(Clone, Debug, Eq, PartialEq)]
struct RepeatToy {
    focus: i64,
}

impl RepeatToy {
    const fn new(focus: i64) -> Self {
        Self { focus }
    }
}

impl LnsProblem for RepeatToy {
    type RepairUndo = i64;
    type StateSnapshot = i64;

    fn fixture_name(&self) -> &str {
        "lns-exploration-repeat-attempts"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        normalized_score(self.focus.abs(), 0)
    }

    fn build_repair_subproblem(
        &self,
        neighborhood: &Neighborhood,
    ) -> Result<RepairSubproblem, constraint_solver_core::LnsRepairBuildFailure> {
        Ok(RepairSubproblem::new(
            format!("{}@{}", neighborhood.name, self.focus),
            neighborhood.free_entities.clone(),
            normalized_score(self.focus.abs(), 0),
        ))
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        let assignment = context.assignment;
        let undo = self.focus;
        let RepairAssignment::FiniteDomain(values) = assignment else {
            return undo;
        };
        if let Some(value) = values.get(FOCUS) {
            self.focus = value;
        }
        undo
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.focus = undo;
    }

    fn snapshot_state(&self) -> Option<Self::StateSnapshot> {
        Some(self.focus)
    }

    fn restore_state(
        &mut self,
        snapshot: Self::StateSnapshot,
    ) -> Result<(), constraint_solver_core::LnsStateRestoreError> {
        self.focus = snapshot;
        Ok(())
    }

    fn state_fingerprint(&self) -> Option<StateFingerprint> {
        Some(StateFingerprint::new(format!("focus:{}", self.focus)))
    }

    fn repair_tabu_keys(
        &self,
        _neighborhood: &Neighborhood,
        assignment: &RepairAssignment,
    ) -> Vec<TabuKey> {
        let RepairAssignment::FiniteDomain(values) = assignment else {
            return Vec::new();
        };
        values
            .get(FOCUS)
            .map(|value| TabuKey::Move(MoveKey::new(format!("focus:{value}"))))
            .into_iter()
            .collect()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct SeededAttemptSelector;

impl NeighborhoodSelector<RepeatToy> for SeededAttemptSelector {
    fn selector_id(&self) -> &str {
        "seeded-attempt"
    }

    fn select(&mut self, _problem: &RepeatToy, _iteration: u64, seed: u64) -> Option<Neighborhood> {
        Some(neighborhood(&format!("seeded-attempt-{seed}")))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RestartSweepSelector;

impl NeighborhoodSelector<RepeatToy> for RestartSweepSelector {
    fn selector_id(&self) -> &str {
        "restart-repeat-sweep"
    }

    fn select(
        &mut self,
        _problem: &RepeatToy,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        Some(neighborhood("setup"))
    }

    fn exploration_sweep(
        &mut self,
        _problem: &RepeatToy,
        _iteration: u64,
        _seed: u64,
        rounds: u64,
    ) -> Option<Vec<Neighborhood>> {
        Some(
            std::iter::repeat_with(|| neighborhood("setup"))
                .take(usize::try_from(rounds).unwrap_or(usize::MAX))
                .collect(),
        )
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct RepeatBackend;

impl RepairBatchBackend for RepeatBackend {
    fn batch_backend_name(&self) -> &'static str {
        "repeat-backend"
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            finite_domain_variables: true,
            weighted_objective: true,
            deterministic_limits: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        let target = target_focus(&subproblem.name, subproblem.current_score.score.values()[0]);
        let mut assignment = CpAssignment::default();
        assignment.insert(EntityId::from(FOCUS), target);
        RepairBatch::from_repair_result(
            self.batch_backend_name(),
            subproblem,
            RepairResult::Repaired {
                evidence: Vec::new(),
                assignment: RepairAssignment::FiniteDomain(assignment),
                score_estimate: Some(normalized_score(target.abs(), 0).score),
            },
        )
    }
}

#[test]
fn default_repeat_attempts_sample_same_operator_twice_from_startup_root() {
    let mut problem = RepeatToy::new(10);
    let mut selector = repeated_operator_selector();

    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepeatBackend,
        LnsOptions::synthetic(19, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_max_sequence_depth(1),
        ),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.returned_score.score.values()[0], 0);
    assert_eq!(report.accepted_count, 1);
    let phase = report
        .exploration_phases
        .first()
        .expect("startup phase evidence should be present");
    assert_eq!(phase.operator_repeat_attempts, 2);
    let singleton_probes = phase
        .probes
        .iter()
        .filter(|probe| probe.sequence_depth == 1)
        .collect::<Vec<_>>();
    assert_eq!(singleton_probes.len(), 2, "{phase:#?}");
    assert_eq!(singleton_probes[0].attempt_index, 0);
    assert_eq!(singleton_probes[0].steps[0].attempt_index, 0);
    assert_eq!(
        singleton_probes[0].sequence_key.steps,
        vec![step_key("op:seeded-attempt", 0)]
    );
    assert_eq!(singleton_probes[1].attempt_index, 1);
    assert_eq!(singleton_probes[1].steps[0].attempt_index, 1);
    assert_eq!(
        singleton_probes[1].sequence_key.steps,
        vec![step_key("op:seeded-attempt", 1)]
    );
    assert!(
        singleton_probes[1].committed,
        "second same-root attempt should expose and commit the better sampled move: {phase:#?}"
    );
}

#[test]
fn restart_sweep_uses_default_repeat_attempts() {
    let mut problem = RepeatToy::new(10);
    let mut selector = RestartSweepSelector;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepeatBackend,
        LnsOptions::synthetic(23, 3)
            .with_archive(
                LnsArchiveOptions::elite(2)
                    .with_selection_policy(LnsArchiveSelectionPolicy::BestScoreThenOldest)
                    .with_restart_after_non_improving_iterations(1),
            )
            .with_exploration(
                LnsExplorationConfig::disabled()
                    .with_restart_iterations(1)
                    .with_max_sequence_depth(1),
            ),
    )
    .expect("LNS run should succeed");

    let restart = report
        .exploration_phases
        .iter()
        .find(|phase| phase.phase_kind == LnsExplorationPhaseKind::Restart)
        .expect("archive restore should trigger restart exploration");

    assert_eq!(restart.operator_repeat_attempts, 2);
    assert!(
        restart
            .probes
            .iter()
            .any(|probe| probe.steps[0].attempt_index == 1),
        "restart exploration should evaluate repeated attempts too: {restart:#?}"
    );
}

#[test]
fn sequence_step_keys_keep_attempts_structured_when_identity_contains_attempt_suffix() {
    let mut problem = RepeatToy::new(10);
    let mut selector = collision_operator_selector();

    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepeatBackend,
        LnsOptions::synthetic(31, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_max_sequence_depth(1),
        ),
    )
    .expect("LNS run should succeed");

    let phase = report
        .exploration_phases
        .first()
        .expect("startup phase evidence should be present");
    let sequence_steps = phase
        .probes
        .iter()
        .map(|probe| probe.sequence_key.steps.clone())
        .collect::<Vec<_>>();

    assert!(
        sequence_steps.contains(&vec![step_key("op:seeded-attempt", 1)]),
        "{sequence_steps:#?}"
    );
    assert!(
        sequence_steps.contains(&vec![step_key("op:seeded-attempt#attempt:1", 0)]),
        "{sequence_steps:#?}"
    );
}

fn neighborhood(name: &str) -> Neighborhood {
    Neighborhood::new(name, vec![EntityId::from(FOCUS)])
}

fn step_key(identity: &str, attempt_index: u32) -> LnsExplorationSequenceStepKey {
    LnsExplorationSequenceStepKey::new(identity, attempt_index)
}

#[expect(
    clippy::expect_used,
    reason = "test fixture construction should fail loudly if a known-valid slot is rejected"
)]
fn repeated_operator_selector() -> LnsOperatorSelector<RepeatToy> {
    let slot = OperatorSelectionSlot::new(seeded_attempt_action(), SeededAttemptSelector)
        .expect("seeded attempt slot should be valid");
    LnsOperatorSelector::segmented_roulette("repeated-attempts")
        .with_slot(slot)
        .expect("selector should accept seeded attempt slot")
}

#[expect(
    clippy::expect_used,
    reason = "test fixture construction should fail loudly if known-valid slots are rejected"
)]
fn collision_operator_selector() -> LnsOperatorSelector<RepeatToy> {
    let first = OperatorSelectionSlot::new(seeded_attempt_action(), SeededAttemptSelector)
        .expect("seeded attempt slot should be valid");
    let collision = OperatorSelectionSlot::new(collision_attempt_action(), SeededAttemptSelector)
        .expect("collision attempt slot should be valid");
    LnsOperatorSelector::segmented_roulette("attempt-collision")
        .with_slot(first)
        .and_then(|selector| selector.with_slot(collision))
        .expect("selector should accept distinct attempt suffix slots")
}

fn seeded_attempt_action() -> LnsOperatorAction {
    let mut action = LnsOperatorAction::new(
        "op:seeded-attempt",
        DestroyOperatorKind::domain("seeded-attempt"),
    );
    action.repair_mode = Some(RepairMode::LocalOptimalityProof);
    action
}

fn collision_attempt_action() -> LnsOperatorAction {
    let mut action = LnsOperatorAction::new(
        "op:seeded-attempt#attempt:1",
        DestroyOperatorKind::domain("seeded-attempt-collision"),
    );
    action.repair_mode = Some(RepairMode::LocalOptimalityProof);
    action
}

fn target_focus(subproblem_name: &str, fallback: i64) -> i64 {
    match subproblem_name {
        "seeded-attempt-20@10" => 0,
        "seeded-attempt-19@10" | "setup@10" | "setup@8" | "setup@9" => 8,
        _ => fallback,
    }
}
