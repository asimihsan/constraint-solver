// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Complete-state archive and restart policy tests.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "Contract fixtures fail loudly when their static schemas or setup are invalid."
)]

#[path = "support/exact_single_selector.rs"]
pub mod exact_single_selector;
#[path = "support/lns_repair_status.rs"]
mod lns_repair_status_fixture;
use lns_repair_status_fixture::built_status;
#[path = "lns_archive/selector_evidence.rs"]
mod selector_evidence;

use constraint_solver_core::{
    CompoundNeighborhoodSelector, CpAssignment, DEFAULT_ARCHIVE_CAPACITY,
    DEFAULT_ARCHIVE_RESTART_AFTER_NON_IMPROVING_ITERATIONS, EntityId, EvaluationStatus,
    LnsArchiveDiversityKey, LnsArchiveEventKind, LnsArchiveFeedback, LnsArchiveOptions,
    LnsArchiveRestoreOutcome, LnsArchiveRetentionMode, LnsArchiveSelectionPolicy, LnsArchiveStatus,
    LnsBuiltRepairStatus, LnsDecisionEvidenceContext, LnsLifecycleEvent, LnsLifecycleObserver,
    LnsOptions, LnsProblem, LnsProposalOccurrenceIdentity, LnsReturnedStateOrigin,
    MultiLevelAcceptancePolicyConfig, MultiLevelScore, Neighborhood, NeighborhoodFeedback,
    NeighborhoodOutcomeKind, NeighborhoodSelector, RepairAssignment, RepairBackend, RepairBatch,
    RepairBatchBackend, RepairCapabilities, RepairEvidence, RepairResult, RepairSubproblem,
    ScoreSchema, SelectorSlot, StateFingerprint, run_lns_with_decision_evidence,
};

#[path = "support/lns_archive_events.rs"]
/// Shared archive event and option fixtures.
pub mod lns_archive_events;

use lns_archive_events::{
    archive_events, archive_options, normalized_archive_feedback_score as evaluated_score,
    restart_selected_event, restart_started_event, restored_event,
};

#[path = "lns_archive/acceptance.rs"]
mod acceptance;
#[path = "lns_archive/provenance.rs"]
mod provenance;

const FOCUS: &str = "entity:focus";

#[test]
fn three_level_scores_drive_best_archive_restart_and_restoration() {
    let report = basin_run(archive_options(
        LnsArchiveSelectionPolicy::BestScoreThenOldest,
    ));

    assert_eq!(report.best_score.score.values(), &[0, 0, 0]);
    assert_eq!(report.returned_score, report.best_score);
    assert!(
        report
            .archive
            .entries
            .iter()
            .all(|entry| { entry.score.score.values().starts_with(&[0, 0]) })
    );
    assert!(
        report.archive.entries.windows(2).all(|pair| {
            let [left, right] = pair else {
                return false;
            };
            left.score
                .score
                .compare(&right.score.score)
                .is_ok_and(std::cmp::Ordering::is_lt)
        }),
        "archive entries should retain lexicographic three-level order"
    );
    let Some(restart) = restart_selected_event(&report) else {
        panic!("expected restart-selected archive event");
    };
    assert_eq!(
        restart.score.as_ref().map(|score| score.score.values()),
        Some(&[0, 0, 5][..])
    );
    assert!(restart.entry_originating_proposal.is_some());
    assert!(restart.causing_proposal.is_none());
    assert!(
        report
            .iterations
            .iter()
            .flat_map(|iteration| &iteration.archive_events)
            .any(|event| event.kind == LnsArchiveEventKind::RestoreCompleted
                && event.restore_outcome == Some(LnsArchiveRestoreOutcome::Restored)
                && event.entry_originating_proposal.is_some()
                && event.causing_proposal.is_none())
    );
    let stream = report.decision_stream.as_ref().expect("decision stream");
    for action in stream.archive_actions().filter(|action| {
        matches!(
            action.action.kind,
            LnsArchiveEventKind::RestartSelected | LnsArchiveEventKind::RestoreCompleted
        )
    }) {
        assert!(action.entry_originating_proposal.is_some());
        assert!(action.causing_proposal.is_none());
    }
}

#[test]
fn archive_disabled_preserves_current_lns_behavior_and_reports() {
    let report = basin_run(LnsArchiveOptions::disabled());

    assert_eq!(report.archive.status, LnsArchiveStatus::Disabled);
    assert_eq!(
        report.archive.entries,
        Vec::<constraint_solver_core::LnsArchiveEntryReport>::new()
    );
    assert!(
        report
            .iterations
            .iter()
            .all(|iteration| iteration.archive_events.is_empty())
    );
    assert_eq!(report.accepted_count, 3);
    assert_eq!(report.best_score.score.values()[2], 5);
}

#[test]
fn seeded_random_archive_selection_is_reproducible() {
    let left = basin_run(archive_options(
        LnsArchiveSelectionPolicy::SeededRandomElite,
    ));
    let right = basin_run(archive_options(
        LnsArchiveSelectionPolicy::SeededRandomElite,
    ));

    assert_eq!(archive_events(&left), archive_events(&right));
    let Some(restart) = restart_selected_event(&left) else {
        panic!("expected restart-selected archive event");
    };
    let reason = restart
        .selection_reason
        .as_ref()
        .expect("seeded restart should explain selection");
    assert_eq!(reason.policy, LnsArchiveSelectionPolicy::SeededRandomElite);
    assert_eq!(
        reason.rng.as_ref().map(|rng| rng.stream_id.as_str()),
        Some("lns-archive-restart")
    );
}

#[test]
fn synthetic_options_use_opinionated_archive_defaults() {
    let archive = LnsOptions::synthetic(1, 1).archive;

    assert_eq!(archive.capacity, DEFAULT_ARCHIVE_CAPACITY);
    assert_eq!(
        archive.restart_after_non_improving_iterations,
        DEFAULT_ARCHIVE_RESTART_AFTER_NON_IMPROVING_ITERATIONS
    );
    assert_eq!(
        archive.selection_policy,
        LnsArchiveSelectionPolicy::RoundRobinElite
    );
}

#[test]
fn archive_restore_feedback_does_not_reward_restarted_weighted_slot() {
    let mut selector = CompoundNeighborhoodSelector::weighted("compound")
        .with_slot(SelectorSlot::new("slot:a", NullSelector).with_initial_weight(4));
    let feedback = NeighborhoodFeedback {
        iteration: 1,
        budget_iterations: 3,
        remaining_iterations: 1,
        neighborhood: Neighborhood::new("worse", vec![EntityId::from(FOCUS)])
            .with_selector_id("slot:a"),
        outcome: NeighborhoodOutcomeKind::AcceptedNonImprovement,
        repair_status: built_status(LnsBuiltRepairStatus::Repaired),
        pre_repair_score: evaluated_score(5),
        post_apply_score: Some(evaluated_score(8)),
        score_delta: Some(
            constraint_solver_core::ScoreDelta::between(&evaluated_score(5), &evaluated_score(8))
                .expect("matching schemas"),
        ),
        score_delta_error: None,
        best_score: evaluated_score(5),
        candidate_count: 1,
        selected_candidate_id: None,
        representative_candidate_id: None,
        archive: LnsArchiveFeedback::from_events(&[restart_started_event(), restored_event()]),
        failure_explanation: None,
    };

    selector.feedback(&feedback);

    assert_eq!(selector.effective_weight("slot:a"), Some(4));
}

fn basin_run(archive: LnsArchiveOptions) -> constraint_solver_core::LnsReport {
    basin_run_with_budget(archive, 3)
}

fn basin_run_with_budget(
    archive: LnsArchiveOptions,
    budget: u64,
) -> constraint_solver_core::LnsReport {
    run_basin(&mut ArchiveProblem::new(10), archive, budget)
}

fn run_basin(
    problem: &mut ArchiveProblem,
    archive: LnsArchiveOptions,
    budget: u64,
) -> constraint_solver_core::LnsReport {
    run_lns_with_decision_evidence(
        problem,
        &mut BasinSelector,
        &ArchiveBackend,
        LnsOptions::synthetic(41, budget)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_archive(archive),
        LnsDecisionEvidenceContext::new(
            format!("run:archive:{budget}"),
            "config:archive-lifecycle",
        )
        .expect("context"),
        &mut ArchiveObserver,
    )
    .unwrap_or_else(|error| panic!("LNS run should succeed: {error}"))
}

struct ArchiveObserver;

impl LnsLifecycleObserver for ArchiveObserver {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ArchiveProblem {
    focus: i64,
    restored_from_archive: bool,
    identity_changed: bool,
    change_identity_on_next_restore: bool,
}

impl ArchiveProblem {
    const fn new(focus: i64) -> Self {
        Self {
            focus,
            restored_from_archive: false,
            identity_changed: false,
            change_identity_on_next_restore: false,
        }
    }
}

impl LnsProblem for ArchiveProblem {
    type RepairUndo = i64;
    type StateSnapshot = i64;

    fn fixture_name(&self) -> &str {
        "lns-archive-toy"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        let schema = ScoreSchema::new(
            "constraint-solver:test-archive-three-level",
            1,
            ["hard", "quality", "stability"],
        )
        .unwrap_or_else(|error| panic!("valid archive test schema: {error}"));
        MultiLevelScore::from_values(
            schema,
            [
                self.focus.div_euclid(10),
                self.focus.div_euclid(10),
                self.focus,
            ],
        )
        .unwrap_or_else(|error| panic!("score arity matches schema: {error}"))
        .evaluated(EvaluationStatus::ModelFeasible)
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
        Some(self.focus)
    }

    fn restore_state(
        &mut self,
        snapshot: Self::StateSnapshot,
    ) -> Result<(), constraint_solver_core::LnsStateRestoreError> {
        self.focus = snapshot;
        self.restored_from_archive = true;
        self.identity_changed = std::mem::take(&mut self.change_identity_on_next_restore);
        Ok(())
    }

    fn state_fingerprint(&self) -> Option<StateFingerprint> {
        Some(if self.identity_changed {
            StateFingerprint::from(format!("different-state:{}", self.focus))
        } else {
            fingerprint(self.focus)
        })
    }

    fn archive_diversity_key(&self) -> Option<LnsArchiveDiversityKey> {
        Some(LnsArchiveDiversityKey::from(format!(
            "focus-bucket:{}",
            self.focus.rem_euclid(2)
        )))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BasinSelector;

impl NeighborhoodSelector<ArchiveProblem> for BasinSelector {
    fn selector_id(&self) -> &str {
        "basin-selector"
    }

    fn select(
        &mut self,
        problem: &ArchiveProblem,
        iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        let name = if problem.restored_from_archive && problem.focus == 5 {
            "finish"
        } else {
            match iteration {
                0 => "improve",
                1 => "worse",
                _ => "trap",
            }
        };
        Some(Neighborhood::new(name, vec![EntityId::from(FOCUS)]))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ScriptedSelector {
    names: Vec<&'static str>,
    index: usize,
}

impl ScriptedSelector {
    const fn new(names: Vec<&'static str>) -> Self {
        Self { names, index: 0 }
    }
}

impl NeighborhoodSelector<ArchiveProblem> for ScriptedSelector {
    fn selector_id(&self) -> &str {
        "scripted-selector"
    }

    fn select(
        &mut self,
        _problem: &ArchiveProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        let name = *self.names.get(self.index)?;
        self.index += 1;
        Some(Neighborhood::new(name, vec![EntityId::from(FOCUS)]))
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct ArchiveBackend;

impl RepairBackend for ArchiveBackend {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        constraint_solver_model::BackendSlot::new(27)
    }
    fn backend_name(&self) -> &'static str {
        "archive-backend"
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
        let value = match subproblem.name.as_str() {
            "finish" => 0,
            "best" => 3,
            "better" => 4,
            "improve" | "duplicate" => 5,
            "trap" => 7,
            "worse" => 8,
            _ => 9,
        };
        let mut assignment = CpAssignment::default();
        assignment.insert(EntityId::from(FOCUS), value);
        RepairResult::Repaired {
            evidence: vec![RepairEvidence::backend_diagnostic(format!(
                "archive-repair:{value}"
            ))],
            assignment: RepairAssignment::FiniteDomain(assignment),
            score_estimate: Some(score(value)),
        }
    }
}

impl RepairBatchBackend for ArchiveBackend {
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

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct NullSelector;

impl NeighborhoodSelector<ArchiveProblem> for NullSelector {
    fn selector_id(&self) -> &str {
        "null-selector"
    }

    fn select(
        &mut self,
        _problem: &ArchiveProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        None
    }
}

fn score(focus: i64) -> MultiLevelScore {
    let schema = ScoreSchema::new(
        "constraint-solver:test-archive-three-level",
        1,
        ["hard", "quality", "stability"],
    )
    .expect("static archive schema is valid");
    MultiLevelScore::from_values(schema, [focus.div_euclid(10), focus.div_euclid(10), focus])
        .expect("three values match archive schema")
}

fn fingerprint(focus: i64) -> StateFingerprint {
    StateFingerprint::from(format!("focus:{focus}"))
}
