// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Live constructor and selected visit commit controls.

use std::{cell::RefCell, rc::Rc};

use super::super::{
    CandidateEvaluationContext, CandidateScores, apply::evaluate_candidate,
    evidence::commit_selected_candidate, support::TrialFingerprintCapture,
};
use super::{RuntimeTrialMeasurement, TrialEvaluation};
use crate::lns::{
    EvaluatedObjectiveState, LnsProblem, ObjectiveStateEvaluator, SelectedCommitCaptureError,
    memory::{LnsMemoryOptions, LnsMemoryState},
    objective_evidence::ObjectiveRuntimeAuthority,
    outcome::IterationContext,
};
use crate::{
    CandidateSelectionRepairAssemblyError, CpAssignment, EvaluatedScore, EvaluationStatus,
    LnsLifecycleEvent, LnsLifecycleObserver, LnsProposalOriginToken,
    MultiLevelAcceptancePolicyConfig, MultiLevelScore, NumericUnit,
    OBJECTIVE_OBSERVATION_SCHEMA_VERSION, ObjectiveComponentDefinition, ObjectiveComponentIdentity,
    ObjectiveObservation, ObjectiveObservationCaptureError, ObjectiveObservationContract,
    ObjectiveObservationSnapshot, ObjectiveParticipation, ObjectiveSemanticRef,
    ObjectiveSemanticVersion, ObjectiveSubjectRef, ProposalApplicationContext,
    ProposalApplicationRole, RepairAssignment, RepairCandidate, RepairCapabilities, RepairSource,
    ScoreSchema, ScoreSchemaIdentity, SearchStateAuthority, SearchStateVisitId,
    SearchStateVisitIdentity, TrialMeasurement, TrialRefusalEvidence,
    ValidatedObjectiveObservationContract,
};

#[derive(Clone, Copy)]
enum Replay {
    Equal,
    StatusMismatch,
    SnapshotMismatch,
    Refused,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SelectedStage {
    Reserved,
    Applied,
    Captured,
    Undone,
    Committed,
}

struct Problem {
    value: i64,
    role: Option<ProposalApplicationRole>,
    undo_count: u32,
    trace: Rc<RefCell<Vec<SelectedStage>>>,
}

fn score(value: i64) -> EvaluatedScore {
    let schema = ScoreSchema::new("fixture-authority", 1, ["cost"]).expect("fixture schema");
    MultiLevelScore::from_values(schema, [value])
        .expect("fixture score")
        .evaluated(EvaluationStatus::ModelFeasible)
}

impl LnsProblem for Problem {
    type RepairUndo = i64;
    type StateSnapshot = crate::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "fixture-private-trial"
    }

    fn current_score(&self) -> EvaluatedScore {
        score(self.value)
    }

    fn apply_repair_assignment(&mut self, context: ProposalApplicationContext<'_>) -> i64 {
        if context.role == ProposalApplicationRole::LnsSelected {
            self.trace.borrow_mut().push(SelectedStage::Applied);
        }
        self.role = Some(context.role);
        std::mem::replace(&mut self.value, 5)
    }

    fn undo_repair_assignment(&mut self, undo: i64) {
        if self.role == Some(ProposalApplicationRole::LnsSelected) {
            self.trace.borrow_mut().push(SelectedStage::Undone);
        }
        self.role = None;
        self.value = undo;
        self.undo_count = self.undo_count.saturating_add(1);
    }
}

struct Evaluator(Replay);

impl ObjectiveStateEvaluator<Problem> for Evaluator {
    fn evaluate(
        &mut self,
        problem: &Problem,
        contract: &ValidatedObjectiveObservationContract,
    ) -> Result<EvaluatedObjectiveState, ObjectiveObservationCaptureError> {
        if matches!(
            (self.0, problem.role),
            (Replay::Refused, Some(ProposalApplicationRole::LnsTrial))
        ) {
            return Err(ObjectiveObservationCaptureError::trial_refused(
                CandidateSelectionRepairAssemblyError::MissingFrozenCandidate {
                    item: "item:focus".into(),
                    candidate: "candidate:unmeasured".into(),
                },
            ));
        }
        let mut evaluated = EvaluatedObjectiveState {
            score: problem.current_score(),
            snapshot: ObjectiveObservationSnapshot {
                schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
                contract_digest: contract.digest().clone(),
                observations: vec![ObjectiveObservation {
                    component_id: "cost".into(),
                    normalized_value: problem.value,
                    subjects: Vec::new(),
                }],
            },
        };
        if problem.role == Some(ProposalApplicationRole::LnsSelected) {
            match self.0 {
                Replay::Equal | Replay::Refused => {}
                Replay::StatusMismatch => {
                    evaluated.score.status = EvaluationStatus::ModelInfeasible;
                }
                Replay::SnapshotMismatch => {
                    evaluated.snapshot.observations[0]
                        .subjects
                        .push(ObjectiveSubjectRef {
                            kind_id: "entity".into(),
                            subject_id: "entity:different".into(),
                        });
                }
            }
            let _valid = contract
                .validate_snapshot(&evaluated.snapshot, &evaluated.score)
                .map_err(|error| {
                    ObjectiveObservationCaptureError::evaluation_failed(format!(
                        "selected replay fixture must be a valid ledger: {error}"
                    ))
                })?;
            problem.trace.borrow_mut().push(SelectedStage::Captured);
        }
        Ok(evaluated)
    }
}

fn contract() -> ValidatedObjectiveObservationContract {
    ObjectiveObservationContract {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        score_schema: ScoreSchemaIdentity {
            name: "fixture-authority".into(),
            version: 1,
            levels: vec!["cost".into()],
        },
        components: vec![ObjectiveComponentDefinition {
            identity: ObjectiveComponentIdentity {
                id: "cost".into(),
                semantic_version: ObjectiveSemanticVersion(1),
                semantic_ref: ObjectiveSemanticRef::new("semantics:cost"),
                numeric_unit: NumericUnit::from("points"),
            },
            participation: ObjectiveParticipation::ScoreLevel("cost".into()),
        }],
        ownership: Vec::new(),
    }
    .validate()
    .expect("fixture objective contract")
}

#[derive(Default)]
struct Visits {
    reserved: Option<SearchStateVisitIdentity>,
    committed: Vec<SearchStateVisitIdentity>,
    trace: Rc<RefCell<Vec<SelectedStage>>>,
}

impl LnsLifecycleObserver for Visits {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}

    fn reserve_selected_search_visit(
        &mut self,
        _proposal: &LnsProposalOriginToken,
        authority: SearchStateAuthority,
    ) -> Option<SearchStateVisitIdentity> {
        assert_eq!(authority, SearchStateAuthority::LiveCurrent);
        self.trace.borrow_mut().push(SelectedStage::Reserved);
        let visit = SearchStateVisitIdentity {
            run_id: "run:fixture".to_owned(),
            ordinal: SearchStateVisitId(1),
        };
        self.reserved = Some(visit.clone());
        Some(visit)
    }

    fn commit_selected_search_visit(&mut self, visit: &SearchStateVisitIdentity) {
        assert_eq!(self.reserved.as_ref(), Some(visit));
        self.trace.borrow_mut().push(SelectedStage::Committed);
        self.committed.push(visit.clone());
    }
}

// These are the actual constructor seams. The compile-only negatives replace
// each final argument separately with the adjacent outbound evidence value.
fn rebuild_measured(trial: TrialEvaluation) -> TrialEvaluation {
    let legacy = trial.project_legacy();
    let TrialEvaluation {
        neighborhood,
        candidate,
        proposal_origin,
        fingerprint_status,
        pre_fingerprint,
        measurement,
    } = trial;
    let RuntimeTrialMeasurement::Measured(live_measurement) = measurement else {
        panic!("fixture must carry the actual measured trial");
    };
    let rebuilt = TrialEvaluation::measured(
        neighborhood,
        candidate,
        proposal_origin,
        fingerprint_status,
        pre_fingerprint,
        live_measurement,
    );
    assert_eq!(rebuilt.project_legacy(), legacy);
    rebuilt
}

fn rebuild_refused(trial: TrialEvaluation) -> TrialEvaluation {
    let legacy = trial.project_legacy();
    let TrialMeasurement::Refused(evidence) = &legacy.evaluation else {
        panic!("fixture must expose the complete refusal");
    };
    let decoded: TrialRefusalEvidence =
        serde_json::from_value(serde_json::to_value(evidence).expect("encoded refusal"))
            .expect("decoded refusal");
    assert_eq!(&decoded, evidence);
    let TrialEvaluation {
        neighborhood,
        candidate,
        proposal_origin,
        fingerprint_status,
        pre_fingerprint,
        measurement,
    } = trial;
    let RuntimeTrialMeasurement::Refused(verified) = measurement else {
        panic!("fixture must carry the actual verified rollback token");
    };
    let rebuilt = TrialEvaluation::refused(
        neighborhood,
        candidate,
        proposal_origin,
        fingerprint_status,
        pre_fingerprint,
        verified,
    );
    assert_eq!(rebuilt.project_legacy(), legacy);
    rebuilt
}

#[test]
fn live_trial_constructors_and_selected_visit_commits_follow_runtime_authority() {
    for replay in [
        Replay::Equal,
        Replay::StatusMismatch,
        Replay::SnapshotMismatch,
        Replay::Refused,
    ] {
        run_case(replay);
    }
}

fn run_case(replay: Replay) {
    let mut problem = Problem {
        value: 10,
        role: None,
        undo_count: 0,
        trace: Rc::default(),
    };
    let mut evaluator = Evaluator(replay);
    let mut objective = ObjectiveRuntimeAuthority::enabled(contract(), &mut evaluator);
    let mut current = objective
        .capture_run_start(&problem)
        .expect("run start")
        .score;
    let mut best = current.clone();
    let mut acceptance = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&current)
        .expect("fixture acceptance");
    let mut memory = LnsMemoryState::new(LnsMemoryOptions::disabled());
    let mut observer = Visits {
        trace: Rc::clone(&problem.trace),
        ..Visits::default()
    };
    let context = IterationContext::new(
        0,
        crate::Neighborhood::new("repairs", Vec::new()),
        "fixture".to_owned(),
        current.clone(),
        RepairCapabilities::default(),
    );
    let candidate = RepairCandidate::new(
        "candidate:fixture",
        RepairSource::new("source:fixture"),
        RepairAssignment::FiniteDomain(CpAssignment::default()),
    );
    let origin = super::super::origin::proposal_origin(&context, 0, &candidate, None)
        .expect("fixture origin");
    let trial = evaluate_candidate(
        &mut problem,
        candidate,
        origin.clone(),
        &TrialFingerprintCapture::RollbackOnly(None),
        &CandidateEvaluationContext {
            iteration: &context,
            current_score: &current,
            best_score: &best,
            acceptance: &acceptance,
            acceptance_thresholds: None,
            memory: &memory,
        },
        &mut observer,
        &mut objective,
    )
    .expect("evaluate a real reversible trial");
    assert_eq!(problem.value, 10);
    assert_eq!(problem.undo_count, 1);
    if matches!(replay, Replay::Refused) {
        let refused = rebuild_refused(trial);
        assert_eq!(refused.proposal_origin(), &origin);
        assert!(
            refused.facts().is_none(),
            "refused trial cannot retain measured facts"
        );
        assert!(
            observer.reserved.is_none(),
            "refusal cannot reserve a selected visit"
        );
        assert!(problem.trace.borrow().is_empty(), "refusal never selects");
        return;
    }

    let mut selected = rebuild_measured(trial);
    selected.mark_selected();
    let mut accepted_count = 0;
    let mut rejected_count = 0;
    let result = commit_selected_candidate(
        &mut problem,
        &selected,
        &context,
        &mut CandidateScores {
            current: &mut current,
            best: &mut best,
            acceptance: &mut acceptance,
            memory: &mut memory,
            accepted_count: &mut accepted_count,
            rejected_count: &mut rejected_count,
            acceptance_thresholds: None,
        },
        &mut observer,
        &mut objective,
    );
    assert_selected_replay(
        replay,
        &problem,
        &observer,
        [&current, &best],
        accepted_count,
        result,
    );
}

fn assert_selected_replay(
    replay: Replay,
    problem: &Problem,
    observer: &Visits,
    scores: [&EvaluatedScore; 2],
    accepted_count: u64,
    result: Result<(), crate::LnsRunError>,
) {
    let expected = match replay {
        Replay::Equal | Replay::Refused => Ok(()),
        Replay::StatusMismatch => Err(SelectedCommitCaptureError::ScoreMismatch.into()),
        Replay::SnapshotMismatch => Err(SelectedCommitCaptureError::SnapshotMismatch.into()),
    };
    assert_eq!(result, expected);
    assert_eq!(
        problem.trace.borrow().as_slice(),
        [
            SelectedStage::Reserved,
            SelectedStage::Applied,
            SelectedStage::Captured,
            if result.is_ok() {
                SelectedStage::Committed
            } else {
                SelectedStage::Undone
            },
        ],
        "reservation precedes selected mutation and capture precedes commit or undo"
    );
    if result.is_ok() {
        assert_eq!(observer.committed.len(), 1);
        assert_eq!(problem.undo_count, 1);
        assert_eq!(problem.value, 5);
        assert_eq!(scores, [&score(5); 2]);
        assert_eq!(accepted_count, 1);
    } else {
        assert!(
            observer.committed.is_empty(),
            "failed reapplication cannot commit a visit"
        );
        assert_eq!(problem.undo_count, 2);
        assert_eq!(problem.value, 10);
        assert_eq!(scores, [&score(10); 2]);
        assert_eq!(accepted_count, 0);
    }
}
