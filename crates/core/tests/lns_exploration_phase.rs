// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Same-root LNS exploration phase integration tests.

#![expect(
    clippy::expect_used,
    reason = "The fixture provides every level from its fixed two-level schema."
)]

#[path = "lns_exploration_phase/completed_horizon.rs"]
mod completed_horizon;
#[path = "support/exact_single_selector.rs"]
pub mod exact_single_selector;
#[path = "lns_exploration_phase/fingerprints.rs"]
pub mod fingerprints;
#[path = "lns_exploration_phase/fixture.rs"]
pub mod fixture;
#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
#[path = "lns_exploration_phase/phase_root.rs"]
mod phase_root;
#[path = "lns_exploration_phase/restart.rs"]
mod restart;
#[path = "lns_exploration_phase/selector_evidence.rs"]
mod selector_evidence;
#[path = "lns_exploration_phase/terminal.rs"]
mod terminal;
use fixture::{NoopObserver, neighborhood, step_keys, target_focus};
use normalized_score_fixture::normalized_score;

use std::{cell::Cell, collections::BTreeMap};

use constraint_solver_core::{
    AcceptancePolicyParameters, AcceptanceReason, CpAssignment, EntityId,
    LnsDecisionEvidenceContext, LnsExplorationConfig, LnsExplorationPhaseDecision,
    LnsExplorationPhaseKind, LnsExplorationProbeOutcome, LnsOptions, LnsProblem, MoveKey,
    MultiLevelAcceptancePolicyConfig, MultiLevelAcceptanceThresholds, Neighborhood,
    NeighborhoodSelector, RepairAssignment, RepairBatch, RepairBatchBackend, RepairCapabilities,
    RepairResult, RepairSubproblem, StateFingerprint, TabuKey,
    lns::{LnsArchiveOptions, LnsArchiveSelectionPolicy},
    run_lns, run_lns_with_decision_evidence,
};

const FOCUS: &str = "entity:focus";

fn two_level_thresholds(hard: i64, soft: i64) -> MultiLevelAcceptanceThresholds {
    let evaluated = normalized_score(0, 0);
    let schema = evaluated.score.schema();
    let limits = schema
        .levels()
        .iter()
        .cloned()
        .zip([hard, soft])
        .collect::<BTreeMap<_, _>>();
    MultiLevelAcceptanceThresholds::new(schema, limits).expect("valid two-level thresholds")
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PhaseToy {
    focus: i64,
    snapshot_available: bool,
    snapshot_focus: Option<i64>,
    fingerprint_available: bool,
    trial_fingerprint_available: bool,
    trial_active: Cell<bool>,
    trial_application_count: Cell<u64>,
    trial_fingerprint_call_count: Cell<u64>,
    search_observations: fixture::SearchObservations,
}

impl LnsProblem for PhaseToy {
    type RepairUndo = i64;
    type StateSnapshot = i64;

    fn fixture_name(&self) -> &str {
        "lns-exploration-phase"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        normalized_score(self.focus.abs(), 0)
    }

    fn observe_search(&self, observation: constraint_solver_core::LnsSearchObservation<'_>) {
        self.capture_search(observation);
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
        let is_trial = context.role == constraint_solver_core::ProposalApplicationRole::LnsTrial;
        self.trial_active.set(is_trial);
        if is_trial {
            self.trial_application_count
                .set(self.trial_application_count.get().saturating_add(1));
        }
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
        self.trial_active.set(false);
    }

    fn snapshot_state(&self) -> Option<Self::StateSnapshot> {
        (self.snapshot_available && self.snapshot_focus.is_none_or(|focus| self.focus == focus))
            .then_some(self.focus)
    }

    fn restore_state(
        &mut self,
        snapshot: Self::StateSnapshot,
    ) -> Result<(), constraint_solver_core::LnsStateRestoreError> {
        self.focus = snapshot;
        Ok(())
    }

    fn state_fingerprint(&self) -> Option<StateFingerprint> {
        if self.trial_active.get() {
            self.trial_fingerprint_call_count
                .set(self.trial_fingerprint_call_count.get().saturating_add(1));
        }
        (self.fingerprint_available
            && (!self.trial_active.get() || self.trial_fingerprint_available))
            .then(|| StateFingerprint::new(format!("focus:{}", self.focus)))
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
struct SweepSelector {
    names: Vec<&'static str>,
    next_evidence_ordinal: u64,
}

impl SweepSelector {
    const fn new(names: Vec<&'static str>) -> Self {
        Self {
            names,
            next_evidence_ordinal: 0,
        }
    }
}

impl NeighborhoodSelector<PhaseToy> for SweepSelector {
    fn selector_id(&self) -> &str {
        "phase-sweep"
    }

    fn select(&mut self, _problem: &PhaseToy, _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        self.names.first().map(|name| neighborhood(name))
    }

    fn exploration_sweep(
        &mut self,
        problem: &PhaseToy,
        _iteration: u64,
        _seed: u64,
        rounds: u64,
    ) -> Option<Vec<Neighborhood>> {
        let names = if problem.focus == 8 && self.names == ["setup", "noise"] {
            vec!["noise"]
        } else if problem.focus == 8 && self.names == ["setup", "noise", "bad"] {
            vec!["noise", "bad"]
        } else {
            self.names.clone()
        };
        (rounds > 0).then(|| {
            (0..rounds)
                .flat_map(|_| names.iter().map(|name| neighborhood(name)))
                .collect()
        })
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct PhaseBackend;

impl RepairBatchBackend for PhaseBackend {
    fn batch_backend_name(&self) -> &'static str {
        "phase-backend"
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
        let Some(target) =
            target_focus(&subproblem.name, subproblem.current_score.score.values()[0])
        else {
            return RepairBatch::timeout();
        };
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
fn startup_sweep_commits_depth_two_sequence_when_prefix_unlocks_best_score() {
    let mut problem = PhaseToy::new(10);
    let mut selector = SweepSelector::new(vec!["setup", "finish"]);

    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &PhaseBackend,
        LnsOptions::synthetic(7, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(4)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(2),
        ),
        LnsDecisionEvidenceContext::new("run:depth-two", "config:depth-two").expect("context"),
        &mut NoopObserver,
    )
    .expect("LNS run should succeed");

    assert_eq!(report.returned_score.score.values()[0], 0);
    assert_eq!(problem.focus, 0);
    assert_eq!(report.accepted_count, 2);
    assert_eq!(report.iterations.len(), 1);
    assert_eq!(report.iterations[0].neighborhood.name, "finish");

    let phase = report
        .exploration_phases
        .first()
        .expect("startup phase evidence should be present");
    for phase_report in &report.exploration_phases {
        phase_report
            .validate()
            .expect("producer startup phase report should validate");
        fingerprints::assert_candidate_fingerprints(phase_report);
    }
    let candidate_rows = report
        .exploration_phases
        .iter()
        .flat_map(|phase_report| &phase_report.probes)
        .flat_map(|probe| &probe.steps)
        .flat_map(|step| &step.candidate_evaluations)
        .collect::<Vec<_>>();
    assert!(
        candidate_rows.iter().any(|candidate| candidate.selected()),
        "startup exploration must retain a selected candidate"
    );
    assert!(
        candidate_rows.iter().any(|candidate| !candidate.selected()),
        "startup exploration must retain rejected candidate trials"
    );
    assert_eq!(phase.decision, LnsExplorationPhaseDecision::CommittedProbe);
    let selected = phase
        .selected_probe_index
        .and_then(|index| phase.probes.get(index))
        .expect("committed probe should be indexed");
    assert_eq!(selected.sequence_key.steps, step_keys(&["setup", "finish"]));
    assert_eq!(selected.sequence_depth, 2);
    assert_eq!(selected.outcome, LnsExplorationProbeOutcome::Committed);
    assert!(
        selected
            .steps
            .iter()
            .all(|step| step.candidate_evaluations.len() == step.candidate_count),
        "continuation reports retain every evaluated candidate"
    );
    assert_eq!(
        selected
            .final_score
            .as_ref()
            .map(|score| score.score.values()[0]),
        Some(0)
    );
    let step_zero_best = &selected.steps[0].best_score;
    let stream = report.decision_stream.as_ref().expect("decision stream");
    let selected_trajectory_ordinal = phase
        .selected_probe_index
        .map(|index| u64::try_from(index).expect("probe ordinal fits u64"));
    let step_one_proposals = stream
        .proposal_decisions()
        .filter(|proposal| {
            proposal.identity.step.trajectory_ordinal == selected_trajectory_ordinal
                && proposal.identity.step.step_decision_ordinal == 1
        })
        .collect::<Vec<_>>();
    assert_ne!(
        step_one_proposals,
        Vec::<&constraint_solver_core::LnsProposalDecisionEvent>::new()
    );
    assert!(step_one_proposals.iter().all(|proposal| {
        proposal.best_so_far_before_decision == *step_zero_best
            && proposal.best_so_far_before_decision != selected.steps[1].best_score
    }));
}

#[test]
fn startup_sweep_explores_all_singletons_before_non_singleton_budget() {
    let mut problem = PhaseToy::new(10);
    let mut selector = SweepSelector::new(vec!["setup", "finish", "noise"]);

    let report = run_lns(
        &mut problem,
        &mut selector,
        &PhaseBackend,
        LnsOptions::synthetic(11, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(2),
        ),
    )
    .expect("LNS run should succeed");

    let phase = report
        .exploration_phases
        .first()
        .expect("startup phase evidence should be present");
    let singleton_keys = phase
        .probes
        .iter()
        .filter(|probe| probe.sequence_depth == 1)
        .map(|probe| probe.sequence_key.steps.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        singleton_keys,
        vec![
            step_keys(&["finish"]),
            step_keys(&["noise"]),
            step_keys(&["setup"]),
        ]
    );
    assert!(
        phase
            .probes
            .iter()
            .filter(|probe| probe.sequence_depth > 1)
            .count()
            <= 1,
        "non-singleton probes should be bounded by the typed budget"
    );
}

#[test]
fn startup_sweep_records_slack_accepted_singleton_without_committing_it() {
    let mut problem = PhaseToy::new(10);
    let mut selector = SweepSelector::new(vec!["setup", "noise"]);

    let report = run_lns(
        &mut problem,
        &mut selector,
        &PhaseBackend,
        LnsOptions::synthetic(13, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(1)
                .with_acceptance_thresholds(two_level_thresholds(1, 0)),
        ),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.returned_score.score.values()[0], 8);
    assert_eq!(report.accepted_count, 1);
    let phase = report
        .exploration_phases
        .first()
        .expect("startup phase evidence should be present");
    let noise_probe = phase
        .probes
        .iter()
        .find(|probe| probe.sequence_key.steps == step_keys(&["noise"]))
        .expect("same-root sweep should record the noise singleton probe");
    assert!(!noise_probe.committed);
    assert_eq!(noise_probe.outcome, LnsExplorationProbeOutcome::Accepted);
    let acceptance = noise_probe.steps[0]
        .acceptance
        .as_ref()
        .expect("slack-accepted probe should carry acceptance evidence");
    assert_eq!(
        acceptance.reason,
        AcceptanceReason::WithinPerLevelThresholds
    );
    assert_eq!(acceptance.deterioration, Some(vec![1, 0]));
}

#[test]
fn startup_sweep_records_memory_rejected_probe_without_blocking_other_singletons() {
    let mut problem = PhaseToy::new(8);
    let mut selector = SweepSelector::new(vec!["setup", "finish"]);
    let tabu_key = TabuKey::Move(MoveKey::new("focus:8"));

    let report = run_lns(
        &mut problem,
        &mut selector,
        &PhaseBackend,
        LnsOptions::synthetic(15, 1)
            .with_tabu_tenure(4)
            .with_initial_tabu_key(tabu_key.clone())
            .with_exploration(
                LnsExplorationConfig::disabled()
                    .with_startup_iterations(1)
                    .with_operator_repeat_attempts(1)
                    .with_max_sequence_depth(1),
            ),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.accepted_count, 1);
    let phase = report
        .exploration_phases
        .first()
        .expect("startup phase evidence should be present");
    let setup_probe = phase
        .probes
        .iter()
        .find(|probe| probe.sequence_key.steps == step_keys(&["setup"]))
        .expect("same-root sweep should record the tabued setup singleton");
    assert_eq!(
        setup_probe.outcome,
        LnsExplorationProbeOutcome::Rejected,
        "{setup_probe:#?}"
    );
    let memory = setup_probe.steps[0]
        .memory
        .as_ref()
        .expect("memory-rejected probe should carry memory evidence");
    let tabu = memory
        .tabu
        .as_ref()
        .expect("memory evidence should include tabu details");
    assert!(tabu.rejected, "{tabu:#?}");
    assert!(tabu.hit_keys.contains(&tabu_key), "{tabu:#?}");
    assert_eq!(report.iterations[0].neighborhood.name, "finish");
}
