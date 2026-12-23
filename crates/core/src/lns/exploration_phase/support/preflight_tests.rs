// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Missing objective-pair preflight ordering contracts.

use std::cell::Cell;

use crate::{
    EvaluatedScore, EvaluationStatus, LnsLifecycleEvent, LnsLifecycleObserver,
    LnsLifecycleRestoreOutcome, MultiLevelScore, NumericUnit, ObjectiveComponentDefinition,
    ObjectiveComponentIdentity, ObjectiveObservation, ObjectiveObservationCaptureError,
    ObjectiveObservationContract, ObjectiveObservationSnapshot, ObjectiveParticipation,
    ObjectiveSemanticRef, ObjectiveSemanticVersion, ScoreSchema, ScoreSchemaIdentity,
    lns::{
        EvaluatedObjectiveState, LnsExplorationPhaseKind, LnsProblem, LnsStateRestoreError,
        ObjectiveRestoreCaptureError, ObjectiveStateEvaluator,
        objective_evidence::{ObjectiveRuntimeAuthority, StoredObjectiveState},
    },
};

use super::{
    ExplorationRootRestoreError, TrajectoryInstallError, install_selected_trajectory, restore_root,
};

#[derive(Default)]
struct CountingProblem {
    score_calls: Cell<usize>,
    snapshot_calls: Cell<usize>,
    fingerprint_calls: Cell<usize>,
    restore_calls: usize,
    snapshot_unavailable: bool,
}

impl LnsProblem for CountingProblem {
    type RepairUndo = ();
    type StateSnapshot = i64;

    fn fixture_name(&self) -> &str {
        "missing-objective-pair-preflight"
    }

    fn current_score(&self) -> EvaluatedScore {
        self.score_calls.set(self.score_calls.get() + 1);
        score()
    }

    fn apply_repair_assignment(
        &mut self,
        _context: crate::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
    }

    fn undo_repair_assignment(&mut self, _undo: Self::RepairUndo) {}

    fn snapshot_state(&self) -> Option<Self::StateSnapshot> {
        self.snapshot_calls.set(self.snapshot_calls.get() + 1);
        (!self.snapshot_unavailable).then_some(0)
    }

    fn restore_state(
        &mut self,
        _snapshot: Self::StateSnapshot,
    ) -> Result<(), LnsStateRestoreError> {
        self.restore_calls += 1;
        Ok(())
    }

    fn state_fingerprint(&self) -> Option<crate::StateFingerprint> {
        self.fingerprint_calls.set(self.fingerprint_calls.get() + 1);
        Some(crate::StateFingerprint::from("state:0"))
    }
}

#[derive(Default)]
struct CountingEvaluator {
    calls: usize,
}

impl ObjectiveStateEvaluator<CountingProblem> for CountingEvaluator {
    fn evaluate(
        &mut self,
        _problem: &CountingProblem,
        _contract: &crate::ValidatedObjectiveObservationContract,
    ) -> Result<EvaluatedObjectiveState, ObjectiveObservationCaptureError> {
        self.calls += 1;
        Err(ObjectiveObservationCaptureError::evaluation_failed(
            "preflight must not evaluate",
        ))
    }
}

#[derive(Default)]
struct CountingObserver {
    searchable_reservations: usize,
    trajectory_reservations: usize,
    events: usize,
    last_restore: Option<LnsLifecycleRestoreOutcome>,
}

impl LnsLifecycleObserver for CountingObserver {
    fn on_lifecycle_event(&mut self, event: &LnsLifecycleEvent) {
        self.events += 1;
        if let LnsLifecycleEvent::ExplorationRootRestore { outcome, .. } = event {
            self.last_restore = Some(*outcome);
        }
    }

    fn reserve_searchable_restore(
        &mut self,
        _kind: crate::SearchableRestoreKind,
        _authority: crate::SearchStateAuthority,
    ) -> Option<crate::SearchStateVisitIdentity> {
        self.searchable_reservations += 1;
        None
    }

    fn reserve_trajectory_installation(
        &mut self,
        _phase_instance_ordinal: u64,
        _trajectory_ordinal: u64,
        _selected_origins: &[crate::LnsProposalOriginToken],
    ) -> Option<crate::SearchStateVisitIdentity> {
        self.trajectory_reservations += 1;
        None
    }
}

#[test]
fn enabled_root_restore_missing_target_pair_preflights_all_callbacks() {
    let mut problem = CountingProblem::default();
    let mut evaluator = CountingEvaluator::default();
    let mut authority = enabled_authority(&mut evaluator);
    let mut observer = CountingObserver::default();

    let error = restore_root(
        &mut problem,
        0,
        &score(),
        None,
        None,
        None,
        LnsExplorationPhaseKind::Startup,
        0,
        Some(0),
        0,
        &mut observer,
        &mut authority,
    )
    .expect_err("missing target pair must fail preflight");

    assert_missing_pair(error);
    assert_no_callbacks(&problem, &evaluator, &observer);
}

#[test]
fn enabled_root_restore_missing_prior_pair_preflights_all_callbacks() {
    let expected = stored_pair();
    let mut problem = CountingProblem::default();
    let mut evaluator = CountingEvaluator::default();
    let mut authority = enabled_authority(&mut evaluator);
    let mut observer = CountingObserver::default();

    let error = restore_root(
        &mut problem,
        0,
        &score(),
        None,
        Some(&expected),
        Some(&expected),
        LnsExplorationPhaseKind::Startup,
        0,
        Some(0),
        0,
        &mut observer,
        &mut authority,
    )
    .expect_err("missing prior pair must fail preflight");

    assert_missing_pair(error);
    assert_no_callbacks(&problem, &evaluator, &observer);
}

#[test]
fn enabled_trajectory_install_missing_target_pair_preflights_all_callbacks() {
    let mut problem = CountingProblem::default();
    let mut evaluator = CountingEvaluator::default();
    let mut authority = enabled_authority(&mut evaluator);
    let mut observer = CountingObserver::default();

    let error = install_selected_trajectory(
        &mut problem,
        1,
        0,
        &score(),
        None,
        &[],
        &score(),
        None,
        None,
        None,
        None,
        None,
        0,
        0,
        &mut observer,
        &mut authority,
    )
    .expect_err("missing target pair must fail preflight");

    match error {
        TrajectoryInstallError::Objective(objective_error) => {
            assert_eq!(
                objective_error.primary,
                ObjectiveRestoreCaptureError::MissingStoredPair
            );
            assert_eq!(objective_error.compensation, None);
        }
        TrajectoryInstallError::State => panic!("expected typed objective error"),
    }
    assert_no_callbacks(&problem, &evaluator, &observer);
}

fn enabled_authority(
    evaluator: &mut CountingEvaluator,
) -> ObjectiveRuntimeAuthority<'_, CountingProblem> {
    ObjectiveRuntimeAuthority::enabled(
        objective_contract().validate().expect("valid contract"),
        evaluator,
    )
}

fn objective_contract() -> ObjectiveObservationContract {
    ObjectiveObservationContract {
        schema_version: crate::OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        score_schema: ScoreSchemaIdentity {
            name: "test:preflight-score".into(),
            version: 1,
            levels: vec!["hard".into()],
        },
        components: vec![ObjectiveComponentDefinition {
            identity: ObjectiveComponentIdentity {
                id: "hard".into(),
                semantic_version: ObjectiveSemanticVersion(1),
                semantic_ref: ObjectiveSemanticRef::from("semantics:hard"),
                numeric_unit: NumericUnit::from("points"),
            },
            participation: ObjectiveParticipation::ScoreLevel("hard".into()),
        }],
        ownership: Vec::new(),
    }
}

fn score() -> EvaluatedScore {
    MultiLevelScore::from_values(
        ScoreSchema::new("test:preflight-score", 1, ["hard"]).expect("schema"),
        [0],
    )
    .expect("score")
    .evaluated(EvaluationStatus::ModelFeasible)
}

fn stored_pair() -> StoredObjectiveState {
    let contract = objective_contract().validate().expect("valid contract");
    let score = score();
    let snapshot = ObjectiveObservationSnapshot {
        schema_version: crate::OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        contract_digest: contract.digest().clone(),
        observations: vec![ObjectiveObservation {
            component_id: "hard".into(),
            normalized_value: 0,
            subjects: Vec::new(),
        }],
    };
    StoredObjectiveState {
        snapshot: contract
            .validate_snapshot(&snapshot, &score)
            .expect("valid snapshot"),
        score,
    }
}

fn assert_missing_pair(error: ExplorationRootRestoreError) {
    match error {
        ExplorationRootRestoreError::Objective(objective_error) => {
            assert_eq!(
                objective_error.primary,
                ObjectiveRestoreCaptureError::MissingStoredPair
            );
            assert_eq!(objective_error.compensation, None);
        }
        ExplorationRootRestoreError::State(_) => panic!("expected typed objective error"),
    }
}

fn assert_no_callbacks(
    problem: &CountingProblem,
    evaluator: &CountingEvaluator,
    observer: &CountingObserver,
) {
    assert_eq!(problem.score_calls.get(), 0);
    assert_eq!(problem.snapshot_calls.get(), 0);
    assert_eq!(problem.fingerprint_calls.get(), 0);
    assert_eq!(problem.restore_calls, 0);
    assert_eq!(evaluator.calls, 0);
    assert_eq!(observer.searchable_reservations, 0);
    assert_eq!(observer.trajectory_reservations, 0);
    assert_eq!(observer.events, 0);
}

#[test]
fn score_only_root_without_fallback_reports_an_unattempted_compensation() {
    let mut problem = CountingProblem {
        snapshot_unavailable: true,
        ..CountingProblem::default()
    };
    let mut authority = ObjectiveRuntimeAuthority::disabled();
    let mut observer = CountingObserver::default();
    let result = restore_root(
        &mut problem,
        0,
        &score(),
        Some(&crate::StateFingerprint::from("different-root")),
        None,
        None,
        LnsExplorationPhaseKind::Startup,
        0,
        Some(0),
        0,
        &mut observer,
        &mut authority,
    );
    assert!(
        matches!(result, Err(ExplorationRootRestoreError::State(_))),
        "the requested root must fail its fingerprint check"
    );
    assert_eq!(problem.restore_calls, 1, "only the requested restore runs");
    assert_eq!(
        observer.events, 2,
        "the attempt and skipped recovery are visible"
    );
    assert_eq!(
        observer.last_restore,
        Some(LnsLifecycleRestoreOutcome::NotAttempted),
        "an absent fallback does not invoke the backend"
    );
}
