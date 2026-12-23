// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Focused transaction tests for the public same-root evaluator.

use super::*;
use crate::{EvaluatedScore, LnsStateRestoreError, ProposalApplicationContext, StateFingerprint};
use std::cell::Cell;

#[derive(Debug)]
struct Fixture {
    value: i64,
    snapshot_available: bool,
    fingerprint_available: bool,
    restore_errors: Vec<Option<LnsStateRestoreError>>,
    restore_calls: usize,
    fingerprint_override: Option<StateFingerprint>,
    score_override: Option<i64>,
    score_calls: Cell<usize>,
}

#[derive(Debug)]
struct NarrowFixture {
    value: i64,
}

impl SameRootProblem for NarrowFixture {
    type StateSnapshot = i64;

    fn same_root_snapshot(&self) -> Option<Self::StateSnapshot> {
        Some(self.value)
    }

    fn same_root_restore(
        &mut self,
        snapshot: Self::StateSnapshot,
    ) -> Result<(), LnsStateRestoreError> {
        self.value = snapshot;
        Ok(())
    }

    fn same_root_fingerprint(&self) -> Option<StateFingerprint> {
        Some(StateFingerprint::from(format!("narrow:{}", self.value)))
    }
}

impl Fixture {
    fn new(value: i64) -> Self {
        Self {
            value,
            snapshot_available: true,
            fingerprint_available: true,
            restore_errors: Vec::new(),
            restore_calls: 0,
            fingerprint_override: None,
            score_override: None,
            score_calls: Cell::new(0),
        }
    }
}

fn score(value: i64) -> EvaluatedScore {
    let schema = crate::ScoreSchema::new("same-root-fixture", 1, ["value"]).expect("schema");
    let score = crate::MultiLevelScore::from_values(schema, [value]).expect("score");
    EvaluatedScore {
        score,
        status: crate::EvaluationStatus::ModelFeasible,
    }
}

impl LnsProblem for Fixture {
    type RepairUndo = i64;
    type StateSnapshot = i64;

    fn fixture_name(&self) -> &str {
        "same-root-fixture"
    }

    fn current_score(&self) -> EvaluatedScore {
        self.score_calls
            .set(self.score_calls.get().saturating_add(1));
        score(self.score_override.unwrap_or(self.value))
    }

    fn apply_repair_assignment(
        &mut self,
        _context: ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        self.value
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.value = undo;
    }

    fn snapshot_state(&self) -> Option<Self::StateSnapshot> {
        self.snapshot_available.then_some(self.value)
    }

    fn restore_state(&mut self, snapshot: Self::StateSnapshot) -> Result<(), LnsStateRestoreError> {
        let restore_failure = self
            .restore_errors
            .get(self.restore_calls)
            .copied()
            .flatten();
        self.restore_calls += 1;
        if let Some(restore_error) = restore_failure {
            return Err(restore_error);
        }
        self.value = snapshot;
        Ok(())
    }

    fn state_fingerprint(&self) -> Option<StateFingerprint> {
        self.fingerprint_available.then(|| {
            self.fingerprint_override
                .clone()
                .unwrap_or_else(|| StateFingerprint::from(format!("value:{}", self.value)))
        })
    }
}

#[test]
fn empty_sweep_restores_and_returns_empty() {
    let mut fixture = Fixture::new(7);
    let actions: &[i64] = &[];
    let outcomes = evaluate_same_root_branches(
        &mut fixture,
        actions,
        |_fixture, _action| Ok::<_, ()>(()),
        |_fixture, _action| Ok::<_, ()>(()),
    )
    .expect("empty sweep");
    assert_eq!(outcomes.as_slice(), []);
    assert_eq!(fixture.value, 7);
}

#[test]
fn narrow_problem_contract_needs_no_solver_score_or_repair_api() {
    let mut fixture = NarrowFixture { value: 10 };
    let outcomes = evaluate_same_root_branches_narrow(
        &mut fixture,
        &[2_i64, 3, 5],
        |state, action| {
            state.value += *action;
            Ok::<_, ()>(())
        },
        |state, _action| Ok::<_, ()>(state.value),
    )
    .expect("narrow sweep");
    assert_eq!(
        outcomes,
        vec![
            SameRootBranchOutcome::Evaluated(12),
            SameRootBranchOutcome::Evaluated(13),
            SameRootBranchOutcome::Evaluated(15),
        ]
    );
    assert_eq!(fixture.value, 10);
}

#[test]
fn outcomes_preserve_order_and_restore_between_actions() {
    let mut fixture = Fixture::new(10);
    let outcomes = evaluate_same_root_branches(
        &mut fixture,
        &[2_i64, 3, 5],
        |state, action| {
            state.value += *action;
            Ok::<_, ()>(())
        },
        |state, _action| Ok::<_, ()>(state.value),
    )
    .expect("sweep");
    assert_eq!(
        outcomes,
        vec![
            SameRootBranchOutcome::Evaluated(12),
            SameRootBranchOutcome::Evaluated(13),
            SameRootBranchOutcome::Evaluated(15),
        ]
    );
    assert_eq!(fixture.value, 10);
}

#[derive(Debug, Eq, PartialEq)]
enum FixtureEvaluation {
    Feasible(i64),
    Infeasible,
}

#[test]
fn aligned_failures_and_infeasible_outcomes_are_preserved() {
    let mut fixture = Fixture::new(4);
    let outcomes = evaluate_same_root_branches(
        &mut fixture,
        &[0_i64, 1, 2],
        |state, action| {
            state.value += *action;
            Ok::<_, ()>(())
        },
        |state, action| {
            if *action == 2 {
                Ok::<_, &str>(FixtureEvaluation::Infeasible)
            } else if *action == 0 {
                Ok(FixtureEvaluation::Feasible(state.value))
            } else {
                Err("evaluate")
            }
        },
    )
    .expect("sweep");
    assert_eq!(
        outcomes,
        vec![
            SameRootBranchOutcome::Evaluated(FixtureEvaluation::Feasible(4)),
            SameRootBranchOutcome::EvaluationError("evaluate"),
            SameRootBranchOutcome::Evaluated(FixtureEvaluation::Infeasible),
        ]
    );
    assert_eq!(fixture.value, 4);
}

#[test]
fn missing_snapshot_and_fingerprint_fail_before_callbacks() {
    let mut no_snapshot = Fixture::new(1);
    no_snapshot.snapshot_available = false;
    let mut no_fingerprint = Fixture::new(1);
    no_fingerprint.fingerprint_available = false;
    assert!(matches!(
        evaluate_same_root_branches(
            &mut no_snapshot,
            &[1_i64],
            |_fixture, _action| Ok::<_, ()>(()),
            |_fixture, _action| Ok::<_, ()>(()),
        ),
        Err(SameRootBranchError::SnapshotUnavailable)
    ));
    assert_eq!(no_snapshot.score_calls.get(), 0);
    assert!(matches!(
        evaluate_same_root_branches(
            &mut no_fingerprint,
            &[1_i64],
            |_fixture, _action| Ok::<_, ()>(()),
            |_fixture, _action| Ok::<_, ()>(()),
        ),
        Err(SameRootBranchError::FingerprintUnavailable)
    ));
    assert_eq!(no_fingerprint.score_calls.get(), 1);
}

#[test]
fn restore_failures_before_action_are_typed() {
    let mut fixture = Fixture::new(1);
    fixture.restore_errors = vec![Some(LnsStateRestoreError::Rejected)];
    let error = evaluate_same_root_branches(
        &mut fixture,
        &[1_i64],
        |_fixture, _action| Ok::<_, ()>(()),
        |_fixture, _action| Ok::<_, ()>(()),
    )
    .expect_err("restore failure");
    assert_eq!(
        error,
        SameRootBranchError::Restore {
            phase: SameRootRestorePhase::BeforeAction(0),
            error: LnsStateRestoreError::Rejected,
        }
    );
    assert_eq!(
        error.state_classification(),
        SameRootStateClassification::RootProven
    );
    assert!(error.state_is_proven_root());
}

#[test]
fn final_restore_rejection_preserves_root_classification() {
    let mut fixture = Fixture::new(1);
    fixture.restore_errors = vec![None, None, Some(LnsStateRestoreError::Rejected)];
    let error = evaluate_same_root_branches(
        &mut fixture,
        &[1_i64],
        |state, _action| {
            state.value = 2;
            Ok::<_, ()>(())
        },
        |_state, _action| Ok::<_, ()>(()),
    )
    .expect_err("final restore failure");
    assert_eq!(
        error.state_classification(),
        SameRootStateClassification::RootProven
    );
    assert!(error.state_is_proven_root());
    assert_eq!(fixture.value, 1);
}

#[test]
fn after_action_restore_rejection_attempts_final_recovery() {
    let mut fixture = Fixture::new(1);
    fixture.restore_errors = vec![None, Some(LnsStateRestoreError::Rejected), None];
    let error = evaluate_same_root_branches(
        &mut fixture,
        &[1_i64],
        |state, _action| {
            state.value = 2;
            Ok::<_, ()>(())
        },
        |_state, _action| Ok::<_, ()>(()),
    )
    .expect_err("after-action restore rejection");
    assert!(error.state_is_proven_root());
    assert!(matches!(
        error,
        SameRootBranchError::Recovery {
            primary,
            recovery: SameRootRecovery::Restored,
        } if matches!(
            *primary,
            SameRootBranchError::Restore {
                phase: SameRootRestorePhase::AfterAction(0),
                error: LnsStateRestoreError::Rejected,
            }
        )
    ));
    assert_eq!(fixture.value, 1);
}

#[test]
fn fingerprint_mismatch_attempts_recovery_and_marks_unusable() {
    let mut fixture = Fixture::new(1);
    let root = StateFingerprint::from("value:1");
    fixture.fingerprint_override = Some(root.clone());
    let error = evaluate_same_root_branches(
        &mut fixture,
        &[1_i64],
        |state, _action| {
            state.fingerprint_override = Some(StateFingerprint::from("wrong"));
            Ok::<_, ()>(())
        },
        |_fixture, _action| Ok::<_, ()>(()),
    )
    .expect_err("fingerprint mismatch");
    assert!(!error.state_is_proven_root());
    assert_eq!(
        error.state_classification(),
        SameRootStateClassification::Unusable
    );
    let SameRootBranchError::Recovery {
        primary,
        recovery: SameRootRecovery::Failed(recovery),
    } = error
    else {
        panic!("expected recovery error");
    };
    assert!(matches!(
        primary.as_ref(),
        SameRootBranchError::FingerprintMismatch {
            phase: SameRootRestorePhase::AfterAction(0),
            expected,
            actual: Some(actual),
        } if expected == &root && actual == &StateFingerprint::from("wrong")
    ));
    assert!(matches!(
        recovery.as_ref(),
        SameRootBranchError::FingerprintMismatch {
            phase: SameRootRestorePhase::Final,
            ..
        }
    ));
}

#[test]
fn unchanged_fingerprint_with_divergent_score_is_typed_and_unusable() {
    let mut fixture = Fixture::new(1);
    let error = evaluate_same_root_branches(
        &mut fixture,
        &[1_i64],
        |state, _action| {
            state.score_override = Some(99);
            Ok::<_, ()>(())
        },
        |_state, _action| Ok::<_, ()>(()),
    )
    .expect_err("score mismatch");
    assert!(!error.state_is_proven_root());
    assert_eq!(
        error.state_classification(),
        SameRootStateClassification::Unusable
    );
    let SameRootBranchError::Recovery {
        primary,
        recovery: SameRootRecovery::Failed(recovery),
    } = error
    else {
        panic!("expected recovery error");
    };
    assert!(matches!(
        primary.as_ref(),
        SameRootBranchError::ScoreMismatch {
            phase: SameRootRestorePhase::AfterAction(0),
            ..
        }
    ));
    assert!(matches!(
        recovery.as_ref(),
        SameRootBranchError::ScoreMismatch {
            phase: SameRootRestorePhase::Final,
            ..
        }
    ));
    assert_eq!(
        fixture.state_fingerprint(),
        Some(StateFingerprint::from("value:1"))
    );
    assert_ne!(fixture.current_score(), score(1));
}

#[test]
fn scored_restore_reports_score_before_fingerprint_when_both_diverge() {
    let mut fixture = Fixture::new(1);
    let error = evaluate_same_root_branches(
        &mut fixture,
        &[1_i64],
        |state, _action| {
            state.score_override = Some(99);
            state.fingerprint_override = Some(StateFingerprint::from("wrong"));
            Ok::<_, ()>(())
        },
        |_state, _action| Ok::<_, ()>(()),
    )
    .expect_err("score mismatch has precedence");
    let SameRootBranchError::Recovery { primary, .. } = error else {
        panic!("expected recovery error");
    };
    assert!(matches!(
        primary.as_ref(),
        SameRootBranchError::ScoreMismatch {
            phase: SameRootRestorePhase::AfterAction(0),
            ..
        }
    ));
}

#[test]
fn repeated_sweeps_are_deterministic_and_non_committing() {
    let actions = [2_i64, 4, 6];
    let mut fixture = Fixture::new(3);
    let first = evaluate_same_root_branches(
        &mut fixture,
        &actions,
        |state, action| {
            state.value += *action;
            Ok::<_, ()>(())
        },
        |state, _action| Ok::<_, ()>(state.value),
    )
    .expect("first sweep");
    let second = evaluate_same_root_branches(
        &mut fixture,
        &actions,
        |state, action| {
            state.value += *action;
            Ok::<_, ()>(())
        },
        |state, _action| Ok::<_, ()>(state.value),
    )
    .expect("second sweep");
    assert_eq!(first, second);
    assert_eq!(fixture.value, 3);
}
