// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Pre-LNS refusals retain complete trial counts without becoming selectable seeds.

use super::*;
use constraint_solver_core::{
    CpAssignment, EntityId, LnsOperatorId, ObjectiveObservationCaptureError,
    ObjectiveRestoreCaptureError, OperatorCandidateDraft, OperatorLifecycleRegistries,
    OperatorWorkContext, PreLnsCandidateLedgerOutcome, PreLnsExecutionError, PreLnsHeuristic,
    PreLnsHeuristicError, PreLnsNoSelectionReason, PreLnsObjectivePrimaryError,
    PreLnsOperatorScheduleConfig, PreLnsOperatorScheduleEntry, PreLnsRegistry,
    PreLnsSelectionRecord, ProposalRefinerRegistry, RepairAssignment, SelectedCommitCaptureError,
    run_lns_with_decision_and_objective_evidence_and_operators,
};

struct ValuesHeuristic {
    id: LnsOperatorId,
    values: Vec<Option<i64>>,
}

impl PreLnsHeuristic<MultiRepairProblem> for ValuesHeuristic {
    fn operator_id(&self) -> &LnsOperatorId {
        &self.id
    }

    fn max_drafts_per_visit(&self) -> u64 {
        u64::try_from(self.values.len()).expect("bounded fixture")
    }

    fn propose(
        &mut self,
        _problem: &MultiRepairProblem,
        _scope: &constraint_solver_core::PreLnsAssignmentScope,
        context: &mut OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, PreLnsHeuristicError> {
        context.reserve_draft_attempts(self.max_drafts_per_visit())?;
        Ok(self
            .values
            .iter()
            .map(|draft_value| {
                let mut assignment = CpAssignment::default();
                if let Some(value) = draft_value {
                    assignment.insert(EntityId::from("entity:focus"), *value);
                }
                OperatorCandidateDraft {
                    assignment: RepairAssignment::FiniteDomain(assignment),
                    source_label: "pre-lns:refusal-control".into(),
                    domain_evidence: Vec::new(),
                }
            })
            .collect())
    }
}

fn run_pre_lns(
    problem: &mut MultiRepairProblem,
    evaluator: &mut RefusalEvaluator,
    values: &[Option<i64>],
) -> Result<LnsReport, Box<LnsRunError>> {
    let (mut registries, options) = pre_lns_fixture(values);
    run_lns_with_decision_and_objective_evidence_and_operators(
        problem,
        &mut NamedSelector::new(Vec::new()),
        &BatchBackend::new(Vec::new()),
        options,
        objective_context("run:pre-lns-refusal"),
        evaluator,
        &mut registries,
        &mut RefusalObserver::default(),
    )
    .map_err(Box::new)
}

fn pre_lns_fixture(
    values: &[Option<i64>],
) -> (OperatorLifecycleRegistries<MultiRepairProblem>, LnsOptions) {
    let maximum = u64::try_from(values.len()).expect("bounded fixture");
    let registries = OperatorLifecycleRegistries::new(
        PreLnsRegistry::new(vec![Box::new(ValuesHeuristic {
            id: "seed:refusal".into(),
            values: values.to_vec(),
        })])
        .expect("registry"),
        ProposalRefinerRegistry::new(Vec::new()).expect("empty refiner registry"),
    );
    let options = LnsOptions {
        pre_lns_operators: PreLnsOperatorScheduleConfig {
            entries: vec![PreLnsOperatorScheduleEntry::enabled(
                "seed:refusal".into(),
                maximum,
                maximum,
            )],
            max_retained_snapshot_bytes: 0x0010_0000,
        },
        ..LnsOptions::synthetic(73, 0)
    };
    (registries, options)
}

#[test]
fn mixed_pre_lns_ledger_counts_refused_applications_and_selects_only_measured_improvement() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evaluator = RefusalEvaluator {
        refuse_values: vec![8],
        ..RefusalEvaluator::default()
    };
    let report = run_pre_lns(&mut problem, &mut evaluator, &[None, Some(8), Some(4)])
        .expect("refused trial allows the next seed candidate");
    let PreLnsSelectionRecord::Selected {
        ledger,
        origin,
        score,
        ..
    } = &report.pre_lns_selections[0]
    else {
        panic!("expected selected measured seed");
    };
    assert_eq!(ledger.normalized_draft_count, 3);
    assert_eq!(ledger.trial_apply_count, 2);
    assert_eq!(ledger.entries.len(), 3);
    assert!(matches!(
        ledger.entries[0].outcome,
        PreLnsCandidateLedgerOutcome::Identity
    ));
    let PreLnsCandidateLedgerOutcome::Refused { refusal } = &ledger.entries[1].outcome else {
        panic!("expected refused ledger entry");
    };
    assert_eq!(
        serde_json::to_value(refusal).expect("refusal"),
        serde_json::to_value(evidence_sink::Diagnostic::of((), &refusal_cause(8))).expect("cause")
    );
    assert!(matches!(&ledger.entries[2].outcome,
        PreLnsCandidateLedgerOutcome::Trial { score: measured, strict_improvement: true, selected: true } if measured == score));
    assert_eq!(origin.candidate_rank, 2);
    assert_eq!(score.score.values(), [4, 0]);
    assert_eq!(problem.focus, 4);
    assert_eq!(problem.applied_values, [8, 4, 4]);
    assert_eq!(problem.undo_values, [8, 4]);
    assert!(!problem.score_observed_values().contains(&8));
    assert_eq!(evaluator.observed_values, [10, 8, 10, 4, 10, 4]);
    assert_eq!(report.best_score, report.seed_score);
    report
        .decision_stream
        .as_ref()
        .expect("stream")
        .validate()
        .expect("canonical mixed pre-LNS stream");
    let wire = serde_json::to_value(&report).expect("report");
    let decoded =
        LnsReport::from_json(&serde_json::to_vec(&wire).expect("bytes")).expect("report reader");
    assert_eq!(serde_json::to_value(decoded).expect("decoded report"), wire);
}

#[test]
fn all_pre_lns_trials_refused_is_distinct_from_measured_non_improvement() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evaluator = RefusalEvaluator {
        refuse_values: vec![8, 6],
        ..RefusalEvaluator::default()
    };
    let report = run_pre_lns(&mut problem, &mut evaluator, &[None, Some(8), Some(6)])
        .expect("all refusals preserve the current seed");
    let PreLnsSelectionRecord::NoSelection { reason, ledger, .. } = &report.pre_lns_selections[0]
    else {
        panic!("expected no selected seed");
    };
    assert_eq!(*reason, PreLnsNoSelectionReason::AllTrialsRefused);
    assert_eq!(ledger.normalized_draft_count, 3);
    assert_eq!(ledger.trial_apply_count, 2);
    assert_eq!(ledger.entries.len(), 3);
    assert!(
        ledger.entries[1..]
            .iter()
            .all(|entry| matches!(entry.outcome, PreLnsCandidateLedgerOutcome::Refused { .. }))
    );
    assert_eq!(problem.focus, 10);
    assert_eq!(problem.applied_values, [8, 6]);
    assert_eq!(problem.undo_values, [8, 6]);
    assert_eq!(report.accepted_count, 0);
    assert_eq!(report.best_score, report.seed_score);
    report
        .decision_stream
        .as_ref()
        .expect("stream")
        .validate()
        .expect("all-refused stream");

    let measured = run_pre_lns(
        &mut MultiRepairProblem::new(10).with_fingerprints(),
        &mut RefusalEvaluator {
            refuse_values: vec![8],
            ..RefusalEvaluator::default()
        },
        &[Some(8), Some(12)],
    )
    .expect("mixed refusal and measured non-improvement");
    assert!(matches!(
        measured.pre_lns_selections[0],
        PreLnsSelectionRecord::NoSelection {
            reason: PreLnsNoSelectionReason::NoStrictImprovement,
            ..
        }
    ));
}

#[test]
fn pre_lns_refusal_rollback_corruption_preserves_primary_and_verification_failure() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    problem.undo_offset = 1;
    let error = run_pre_lns(
        &mut problem,
        &mut RefusalEvaluator {
            refuse_values: vec![8],
            ..RefusalEvaluator::default()
        },
        &[Some(8), Some(4)],
    )
    .expect_err("corrupt rollback stops pre-LNS");
    let LnsRunError::PreLnsExecution(PreLnsExecutionError::ObjectiveTransaction(transaction)) =
        *error
    else {
        panic!("expected pre-LNS transaction error");
    };
    let PreLnsObjectivePrimaryError::TrialCapture { source } = transaction.primary else {
        panic!("expected retained primary trial cause");
    };
    let LnsRunError::ObjectiveCapture(ObjectiveObservationCaptureError::TrialRefused { refusal }) =
        *source
    else {
        panic!("expected the declared refusal");
    };
    assert_eq!(
        serde_json::to_value(refusal).expect("refusal"),
        serde_json::to_value(evidence_sink::Diagnostic::of((), &refusal_cause(8))).expect("cause")
    );
    assert_eq!(
        transaction.restore_verification,
        Some(ObjectiveRestoreCaptureError::ScoreMismatch)
    );
    assert_eq!(problem.focus, 11);
    assert_eq!(problem.applied_values, [8]);
    assert_eq!(problem.undo_values, [8]);
}

#[test]
fn pre_lns_refusal_at_selected_capture_is_fatal_and_verified_after_undo() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evaluator = RefusalEvaluator {
        refuse_calls: vec![4],
        ..RefusalEvaluator::default()
    };
    let error = run_pre_lns(&mut problem, &mut evaluator, &[Some(8)])
        .expect_err("selected seed needs measurement");
    let LnsRunError::PreLnsExecution(PreLnsExecutionError::ObjectiveTransaction(transaction)) =
        *error
    else {
        panic!("expected pre-LNS transaction error");
    };
    assert!(matches!(
        transaction.primary,
        PreLnsObjectivePrimaryError::SelectedCapture {
            source: SelectedCommitCaptureError::Capture {
                source: ObjectiveObservationCaptureError::TrialRefused { .. }
            }
        }
    ));
    assert!(transaction.restore_verification.is_none());
    assert_eq!(problem.focus, 10);
    assert_eq!(problem.applied_values, [8, 8]);
    assert_eq!(problem.undo_values, [8, 8]);
    assert_eq!(evaluator.observed_values, [10, 8, 10, 8, 10]);
}

#[test]
fn pre_lns_refusal_at_restore_verification_is_fatal_after_exactly_one_undo() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evaluator = RefusalEvaluator {
        refuse_calls: vec![3],
        ..RefusalEvaluator::default()
    };
    let error = run_pre_lns(&mut problem, &mut evaluator, &[Some(8)])
        .expect_err("restored seed needs measurement");
    let LnsRunError::PreLnsExecution(PreLnsExecutionError::ObjectiveTransaction(transaction)) =
        *error
    else {
        panic!("expected pre-LNS transaction error");
    };
    assert!(matches!(
        transaction.primary,
        PreLnsObjectivePrimaryError::TrialRestoreVerification {
            source: ObjectiveRestoreCaptureError::Capture {
                source: ObjectiveObservationCaptureError::TrialRefused { .. }
            }
        }
    ));
    assert!(transaction.restore_verification.is_none());
    assert_eq!(problem.focus, 10);
    assert_eq!(problem.applied_values, [8]);
    assert_eq!(problem.undo_values, [8]);
}

#[test]
fn pre_lns_undeclared_evaluator_defect_is_fatal_with_successful_rollback_evidence() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let error = run_pre_lns(
        &mut problem,
        &mut RefusalEvaluator {
            fatal_calls: vec![2],
            ..RefusalEvaluator::default()
        },
        &[Some(8), Some(4)],
    )
    .expect_err("typed fatal cause is never classified as a refusal");
    let LnsRunError::PreLnsExecution(PreLnsExecutionError::ObjectiveTransaction(transaction)) =
        *error
    else {
        panic!("expected pre-LNS transaction error");
    };
    let PreLnsObjectivePrimaryError::TrialCapture { source } = transaction.primary else {
        panic!("expected trial capture defect");
    };
    assert!(matches!(
        *source,
        LnsRunError::ObjectiveCapture(ObjectiveObservationCaptureError::TypedEvaluationFailed(_))
    ));
    assert!(transaction.restore_verification.is_none());
    assert_eq!(problem.focus, 10);
    assert_eq!(problem.applied_values, [8]);
    assert_eq!(problem.undo_values, [8]);
}

#[test]
fn pre_lns_reader_rejects_refusal_count_reason_and_score_forgery() {
    let report = run_pre_lns(
        &mut MultiRepairProblem::new(10).with_fingerprints(),
        &mut RefusalEvaluator {
            refuse_values: vec![8],
            ..RefusalEvaluator::default()
        },
        &[Some(8)],
    )
    .expect("all-refused report");
    for change_count in [true, false] {
        let mut stream = report.decision_stream.clone().expect("stream");
        let selection = stream
            .events
            .iter_mut()
            .find_map(|event| {
                if let LnsDecisionEvent::PreLnsSelectionTransition(transition) = event {
                    Some(&mut transition.selection)
                } else {
                    None
                }
            })
            .expect("pre-LNS selection");
        let PreLnsSelectionRecord::NoSelection { reason, ledger, .. } = selection else {
            panic!("all-refused selection");
        };
        if change_count {
            ledger.trial_apply_count = 0;
        } else {
            *reason = PreLnsNoSelectionReason::NoStrictImprovement;
        }
        assert!(matches!(
            stream.validate(),
            Err(constraint_solver_core::LnsDecisionStreamError::InvalidPreLnsSelectionTransition)
        ));
    }
    let mut wire = serde_json::to_value(&report.pre_lns_selections[0]).expect("selection JSON");
    wire["ledger"]["entries"][0]["outcome"]["score"] =
        serde_json::to_value(&report.seed_score).expect("score JSON");
    let error = serde_json::from_value::<PreLnsSelectionRecord>(wire)
        .expect_err("refused ledger entries cannot carry a measured score");
    assert_eq!(error.classify(), serde_json::error::Category::Data);
    assert!(error.to_string().starts_with("unknown field `score`"));
}
