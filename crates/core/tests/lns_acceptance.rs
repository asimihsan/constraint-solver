// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS acceptance policy integration tests.

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    AcceptanceOutcome, CpAssignment, EntityId, LnsFinalStateOutcome, LnsFinalStatePolicy,
    LnsOptions, LnsProblem, LnsStateSnapshotStatus, MultiLevelAcceptancePolicyConfig, Neighborhood,
    NeighborhoodSelector, RepairAssignment, RepairBackend, RepairBatch, RepairBatchBackend,
    RepairCapabilities, RepairEvidence, RepairResult, RepairSubproblem, run_lns,
};

const FOCUS: &str = "entity:focus";

#[derive(Clone, Debug, Eq, PartialEq)]
struct ToyProblem {
    focus: i64,
    snapshots_enabled: bool,
    restore_behavior: ToyRestoreBehavior,
}

impl ToyProblem {
    const fn new(focus: i64) -> Self {
        Self {
            focus,
            snapshots_enabled: true,
            restore_behavior: ToyRestoreBehavior::Accept,
        }
    }

    const fn without_snapshots(focus: i64) -> Self {
        Self {
            focus,
            snapshots_enabled: false,
            restore_behavior: ToyRestoreBehavior::Accept,
        }
    }

    const fn reject_best_restore(focus: i64) -> Self {
        Self {
            focus,
            snapshots_enabled: true,
            restore_behavior: ToyRestoreBehavior::RejectBestAfterMutation,
        }
    }

    const fn unsupported_best_restore(focus: i64) -> Self {
        Self {
            focus,
            snapshots_enabled: true,
            restore_behavior: ToyRestoreBehavior::UnsupportedBest,
        }
    }

    const fn mismatched_best_restore(focus: i64) -> Self {
        Self {
            focus,
            snapshots_enabled: true,
            restore_behavior: ToyRestoreBehavior::MismatchBest,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ToyRestoreBehavior {
    Accept,
    RejectBestAfterMutation,
    UnsupportedBest,
    MismatchBest,
}

impl LnsProblem for ToyProblem {
    type RepairUndo = i64;
    type StateSnapshot = i64;

    fn fixture_name(&self) -> &str {
        "lns-acceptance-toy"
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

    fn snapshot_state(&self) -> Option<Self::StateSnapshot> {
        self.snapshots_enabled.then_some(self.focus)
    }

    fn restore_state(
        &mut self,
        snapshot: Self::StateSnapshot,
    ) -> Result<(), constraint_solver_core::LnsStateRestoreError> {
        if self.restore_behavior == ToyRestoreBehavior::RejectBestAfterMutation && snapshot == 3 {
            self.focus = 99;
            return Err(constraint_solver_core::LnsStateRestoreError::Rejected);
        }
        if self.restore_behavior == ToyRestoreBehavior::UnsupportedBest && snapshot == 3 {
            return Err(constraint_solver_core::LnsStateRestoreError::Unsupported);
        }
        if self.restore_behavior == ToyRestoreBehavior::MismatchBest && snapshot == 3 {
            self.focus = 5;
            return Ok(());
        }
        self.focus = snapshot;
        Ok(())
    }
}

#[test]
fn restore_best_known_without_snapshot_fails_closed() {
    let backend = ScriptedBackend;
    let mut problem = ToyProblem::without_snapshots(4);
    let mut selector = selector();

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(4, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.latest_accepted_score.score.values()[0], 4);
    assert_eq!(report.best_score.score.values()[0], 3);
    assert_eq!(report.returned_score.score.values()[0], 4);
    assert_eq!(report.returned_score.score.values()[0], 4);
    assert_eq!(problem.focus, 4);
    assert_eq!(
        report.final_state.snapshot_status,
        LnsStateSnapshotStatus::Unavailable
    );
    assert_eq!(
        report.final_state.outcome,
        LnsFinalStateOutcome::SnapshotUnavailable
    );
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ScriptedSelector {
    names: Vec<&'static str>,
}

impl ScriptedSelector {
    const fn new(names: Vec<&'static str>) -> Self {
        Self { names }
    }
}

impl NeighborhoodSelector<ToyProblem> for ScriptedSelector {
    fn selector_id(&self) -> &str {
        "scripted"
    }

    fn select(
        &mut self,
        _problem: &ToyProblem,
        iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        let name = self.names.get(usize::try_from(iteration).ok()?)?;
        Some(
            Neighborhood::new(*name, vec![EntityId::from(FOCUS)])
                .with_reason(format!("scripted:{name}")),
        )
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct ScriptedBackend;

impl RepairBackend for ScriptedBackend {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        constraint_solver_model::BackendSlot::new(23)
    }
    fn backend_name(&self) -> &'static str {
        "scripted-acceptance"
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
        let focus = match subproblem.name.as_str() {
            "improve" => 3,
            "worse" => 4,
            _ => 9,
        };
        repaired_focus(subproblem, focus)
    }
}

impl RepairBatchBackend for ScriptedBackend {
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

fn repaired_focus(subproblem: &RepairSubproblem, focus: i64) -> RepairResult {
    let mut assignment = CpAssignment::default();
    assignment.insert(EntityId::from(FOCUS), focus);
    RepairResult::Repaired {
        evidence: vec![RepairEvidence::backend_diagnostic(format!(
            "scripted-repair:{}",
            subproblem.name
        ))],
        assignment: RepairAssignment::FiniteDomain(assignment),
        score_estimate: Some(normalized_score(focus.abs(), 0).score),
    }
}

fn selector() -> ScriptedSelector {
    ScriptedSelector::new(vec!["improve", "worse"])
}

#[test]
fn late_acceptance_records_accepted_non_improving_lns_candidate() {
    let backend = ScriptedBackend;
    let mut problem = ToyProblem::new(4);
    let mut selector = selector();

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(4, 2).with_acceptance(MultiLevelAcceptancePolicyConfig::late(2)),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.returned_score.score.values()[0], 4);
    assert_eq!(report.latest_accepted_score.score.values()[0], 4);
    assert_eq!(report.returned_score.score.values()[0], 4);
    assert_eq!(report.best_score.score.values()[0], 3);
    assert_eq!(report.final_state.policy, LnsFinalStatePolicy::LastAccepted);
    assert_eq!(
        report.final_state.snapshot_status,
        LnsStateSnapshotStatus::NotRequested
    );
    assert_eq!(
        report.final_state.outcome,
        LnsFinalStateOutcome::LatestAccepted
    );
    assert_eq!(report.accepted_count, 2);
    let latest = report.iterations[1]
        .candidate_evaluations
        .iter()
        .find(|candidate| candidate.selected())
        .expect("latest accepted proposal");
    assert_eq!(
        report.returned_state_origin,
        constraint_solver_core::LnsReturnedStateOrigin::Proposal {
            occurrence: constraint_solver_core::LnsProposalOccurrenceIdentity::from(
                &latest.proposal_origin,
            ),
        }
    );
    assert_eq!(problem.focus, 4);
    assert!(report.iterations[1].accepted);

    let Some(acceptance) = report.iterations[1].acceptance.as_ref() else {
        panic!("expected acceptance evidence");
    };
    assert_eq!(
        acceptance.outcome,
        AcceptanceOutcome::AcceptedNonImprovement
    );
    assert_eq!(acceptance.current.score.values()[0], 3);
    assert_eq!(acceptance.candidate.score.values()[0], 4);
    assert_eq!(acceptance.best.score.values()[0], 3);
}

#[test]
fn restore_best_known_leaves_domain_at_best_accepted_state() {
    let backend = ScriptedBackend;
    let mut problem = ToyProblem::new(4);
    let mut selector = selector();

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(4, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.latest_accepted_score.score.values()[0], 4);
    assert_eq!(report.best_score.score.values()[0], 3);
    assert_eq!(report.returned_score.score.values()[0], 3);
    assert_eq!(report.returned_score.score.values()[0], 3);
    assert_eq!(problem.focus, 3);
    assert_eq!(
        report.final_state.snapshot_status,
        LnsStateSnapshotStatus::Available
    );
    assert_eq!(
        report.final_state.outcome,
        LnsFinalStateOutcome::RestoredBestKnown
    );
    let best = report.iterations[0]
        .candidate_evaluations
        .iter()
        .find(|candidate| candidate.selected())
        .expect("best proposal");
    assert_eq!(
        report.returned_state_origin,
        constraint_solver_core::LnsReturnedStateOrigin::Proposal {
            occurrence: constraint_solver_core::LnsProposalOccurrenceIdentity::from(
                &best.proposal_origin,
            ),
        }
    );
}

#[test]
fn restore_best_known_rejected_snapshot_falls_back_to_latest_accepted_state() {
    let backend = ScriptedBackend;
    let mut problem = ToyProblem::reject_best_restore(4);
    let mut selector = selector();

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(4, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.latest_accepted_score.score.values()[0], 4);
    assert_eq!(report.best_score.score.values()[0], 3);
    assert_eq!(report.returned_score.score.values()[0], 4);
    assert_eq!(report.returned_score.score.values()[0], 4);
    assert_eq!(problem.focus, 4);
    assert_eq!(
        report.final_state.snapshot_status,
        LnsStateSnapshotStatus::Available
    );
    assert_eq!(
        report.final_state.outcome,
        LnsFinalStateOutcome::RestoreRejected
    );
}

#[test]
fn restore_best_known_unsupported_snapshot_falls_back_to_latest_accepted_state() {
    let backend = ScriptedBackend;
    let mut problem = ToyProblem::unsupported_best_restore(4);
    let mut selector = selector();

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(4, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.latest_accepted_score.score.values()[0], 4);
    assert_eq!(report.best_score.score.values()[0], 3);
    assert_eq!(report.returned_score.score.values()[0], 4);
    assert_eq!(report.returned_score.score.values()[0], 4);
    assert_eq!(problem.focus, 4);
    assert_eq!(
        report.final_state.snapshot_status,
        LnsStateSnapshotStatus::Available
    );
    assert_eq!(
        report.final_state.outcome,
        LnsFinalStateOutcome::RestoreUnsupported
    );
}

#[test]
fn restore_best_known_mismatched_snapshot_falls_back_to_latest_accepted_state() {
    let backend = ScriptedBackend;
    let mut problem = ToyProblem::mismatched_best_restore(4);
    let mut selector = selector();

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(4, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.latest_accepted_score.score.values()[0], 4);
    assert_eq!(report.best_score.score.values()[0], 3);
    assert_eq!(report.returned_score.score.values()[0], 4);
    assert_eq!(report.returned_score.score.values()[0], 4);
    assert_eq!(problem.focus, 4);
    assert_eq!(
        report.final_state.snapshot_status,
        LnsStateSnapshotStatus::Available
    );
    assert_eq!(
        report.final_state.outcome,
        LnsFinalStateOutcome::RestoredScoreMismatch
    );
}

#[test]
fn default_greedy_rejects_same_non_improving_lns_candidate() {
    let backend = ScriptedBackend;
    let mut problem = ToyProblem::new(4);
    let mut selector = selector();

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(4, 2),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.returned_score.score.values()[0], 3);
    assert_eq!(report.best_score.score.values()[0], 3);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 1);
    assert_eq!(problem.focus, 3);
    assert!(!report.iterations[1].accepted);

    let Some(acceptance) = report.iterations[1].acceptance.as_ref() else {
        panic!("expected acceptance evidence");
    };
    assert_eq!(acceptance.outcome, AcceptanceOutcome::Rejected);
}
