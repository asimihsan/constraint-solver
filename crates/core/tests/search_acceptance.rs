// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Local-search acceptance policy integration tests.

#![allow(
    clippy::expect_used,
    reason = "contract fixtures fail loudly when their static schemas are invalid"
)]

use constraint_solver_core::{
    AcceptanceOutcome, EvaluatedScore, EvaluationStatus, MoveKey, MultiLevelAcceptancePolicyConfig,
    MultiLevelScore, RegionKey, ReversibleProblem, ScoreSchema, SearchBudget, SearchOptions,
    StopReason, run_search, telemetry::TraceEventKind,
};

#[derive(Clone, Debug, Eq, PartialEq)]
struct EscapeProblem {
    value: i64,
}

impl EscapeProblem {
    const fn new(value: i64) -> Self {
        Self { value }
    }
}

fn score(value: i64) -> EvaluatedScore {
    MultiLevelScore::from_values(
        ScoreSchema::new("search-escape", 1, ["distance-to-zero"])
            .expect("static search schema is valid"),
        [value.abs()],
    )
    .expect("one fixture value matches one level")
    .evaluated(EvaluationStatus::ModelFeasible)
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct EscapeMove {
    next_value: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct EscapeUndo {
    previous_value: i64,
}

impl ReversibleProblem for EscapeProblem {
    type Move = EscapeMove;
    type Undo = EscapeUndo;

    fn fixture_name(&self) -> &str {
        "search-acceptance-escape"
    }

    fn current_score(&self) -> EvaluatedScore {
        score(self.value)
    }

    fn propose_moves(&self, iteration: u64, _seed: u64) -> Vec<Self::Move> {
        match iteration {
            0 => vec![EscapeMove { next_value: 3 }],
            1 => vec![EscapeMove { next_value: 4 }],
            2 => vec![EscapeMove { next_value: 0 }],
            _ => Vec::new(),
        }
    }

    fn move_key(&self, candidate: &Self::Move) -> MoveKey {
        MoveKey::new(format!("escape:{}", candidate.next_value))
    }

    fn apply(&mut self, candidate: &Self::Move) -> Self::Undo {
        let previous_value = self.value;
        self.value = candidate.next_value;
        EscapeUndo { previous_value }
    }

    fn undo(&mut self, undo: Self::Undo) {
        self.value = undo.previous_value;
    }

    fn dirty_regions(&self, _candidate: &Self::Move) -> Vec<RegionKey> {
        vec![RegionKey::from("escape")]
    }
}

#[test]
fn late_acceptance_uses_non_improving_local_search_candidate_to_escape_stall() {
    let mut problem = EscapeProblem::new(4);

    let report = run_search(
        &mut problem,
        SearchBudget::iterations(11, 3).with_target_score(score(0)),
        SearchOptions::default().with_acceptance(MultiLevelAcceptancePolicyConfig::late(2)),
    )
    .expect("search scores share a model-feasible schema");

    assert_eq!(report.stop_reason, StopReason::TargetScoreReached);
    assert_eq!(report.final_score.score.values(), &[0]);
    assert_eq!(report.best_score.score.values(), &[0]);
    assert_eq!(report.accepted_count, 3);

    assert!(report.events.iter().any(|event| {
        event.kind == TraceEventKind::MoveAccepted
            && event.acceptance.as_ref().is_some_and(|acceptance| {
                acceptance.outcome == AcceptanceOutcome::AcceptedNonImprovement
                    && acceptance.current.score.values() == [3]
                    && acceptance.candidate.score.values() == [4]
            })
    }));
}

#[test]
fn default_greedy_rejects_non_improving_local_search_candidate() {
    let mut problem = EscapeProblem::new(4);

    let report = run_search(
        &mut problem,
        SearchBudget::iterations(11, 3).with_target_score(score(0)),
        SearchOptions::default(),
    )
    .expect("search scores share a model-feasible schema");

    assert_eq!(report.stop_reason, StopReason::NoAcceptedMove);
    assert_eq!(report.final_score.score.values(), &[3]);
    assert_eq!(report.best_score.score.values(), &[3]);
    assert_eq!(report.accepted_count, 1);

    assert!(report.events.iter().any(|event| {
        event.kind == TraceEventKind::MoveRejected
            && event
                .acceptance
                .as_ref()
                .is_some_and(|acceptance| acceptance.outcome == AcceptanceOutcome::Rejected)
    }));
}

#[test]
fn search_report_keeps_best_score_when_latest_accepted_score_is_worse() {
    let mut problem = EscapeProblem::new(4);

    let report = run_search(
        &mut problem,
        SearchBudget::iterations(11, 2),
        SearchOptions::default().with_acceptance(MultiLevelAcceptancePolicyConfig::late(2)),
    )
    .expect("search scores share a model-feasible schema");

    assert_eq!(report.final_score.score.values(), &[4]);
    assert_eq!(report.best_score.score.values(), &[3]);
    assert_eq!(problem.value, 4);
}

#[test]
fn search_rejects_target_from_another_schema() {
    let mut problem = EscapeProblem::new(4);
    let target = MultiLevelScore::from_values(
        ScoreSchema::new("other-search", 1, ["distance-to-zero"])
            .expect("static alternate schema is valid"),
        [0],
    )
    .expect("one value matches one level")
    .evaluated(EvaluationStatus::ModelFeasible);

    let result = run_search(
        &mut problem,
        SearchBudget::iterations(11, 3).with_target_score(target),
        SearchOptions::default(),
    );

    assert!(matches!(
        result,
        Err(constraint_solver_core::SearchRunError::TargetSchema(_))
    ));
}
