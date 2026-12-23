// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::{collections::VecDeque, time::Duration};

use constraint_solver_core::{
    CandidateSelectionAssignment, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionPoolPhaseMetrics, CandidateSelectionPoolPolicy,
    CandidateSelectionPoolRequest, CandidateSelectionProblem, CpSolveBudget,
    ValidatedCandidateModel,
};

use super::{
    BACKEND_SLOT, BackendEvidence, CandidateKey, CandidateSelectionSearchTermination,
    CandidateSelectionStatus, CandidateSelectionTerminalCause,
    CandidateSelectionTerminationDisposition, CandidateSolveContext, NonZeroUsize,
    PoolReportProducer, PoolSearch, PoolStage,
};

struct ScriptedStages(VecDeque<PoolStage>);

impl PoolReportProducer for ScriptedStages {
    fn next_report(
        &mut self,
        _excluded_assignments: &[Vec<CandidateKey>],
        _requested_budget: CpSolveBudget,
        _budget_after_setup: &dyn Fn() -> Option<CpSolveBudget>,
    ) -> PoolStage {
        self.0.pop_front().expect("expected scripted stage")
    }

    fn take_metrics(&mut self) -> CandidateSelectionPoolPhaseMetrics {
        CandidateSelectionPoolPhaseMetrics::default()
    }
}

fn problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("stage-stops").with_item(CandidateSelectionItem::new(
        "item",
        ["first", "second", "third"]
            .into_iter()
            .map(CandidateSelectionCandidate::new)
            .collect(),
    ))
}

fn stage(
    context: CandidateSolveContext<'_>,
    candidate: &str,
    status: CandidateSelectionStatus,
) -> PoolStage {
    let mut assignment = CandidateSelectionAssignment::default();
    assignment.insert("item".into(), candidate.into());
    let selected = context.index().selected_candidate_keys(&assignment);
    super::super::encoding::solved_report(context, status, assignment, &selected, Vec::new()).into()
}

#[test]
fn extra_feasible_witness_does_not_erase_stage_budget_stop() {
    let problem = problem();
    let model = ValidatedCandidateModel::new(&problem).expect("three-choice model");
    let original_limit = Duration::from_secs(60);
    let stage_limit = Duration::from_secs(1);
    let context = CandidateSolveContext::builder()
        .index(model.index())
        .budget(CpSolveBudget::TimeLimit(original_limit))
        .pool(CandidateSelectionPoolRequest::new(
            NonZeroUsize::new(2).expect("nonzero capacity"),
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build();
    let stage_context = context.single_with_budget(CpSolveBudget::TimeLimit(stage_limit));
    let stages = ScriptedStages(VecDeque::from([
        stage(stage_context, "first", CandidateSelectionStatus::Optimal),
        stage(stage_context, "second", CandidateSelectionStatus::Optimal),
        stage(stage_context, "third", CandidateSelectionStatus::Feasible),
    ]));
    let outcome = PoolSearch::new(context, stages).solve();
    assert_eq!(
        outcome.termination(),
        &CandidateSelectionTerminationDisposition::Terminated(
            CandidateSelectionSearchTermination::TimeBudgetExhausted {
                limit: original_limit,
            },
        )
    );
    let report = outcome.into_pool_report();
    assert_eq!(report.status(), CandidateSelectionStatus::Feasible);
    assert_eq!(report.observed_count(), 3);
    assert_eq!(report.returned_count(), 2);
}

#[test]
fn malformed_extra_assignment_does_not_prove_an_omission() {
    let problem = problem();
    let model = ValidatedCandidateModel::new(&problem).expect("three-choice model");
    let context = CandidateSolveContext::builder()
        .index(model.index())
        .budget(CpSolveBudget::Unbounded)
        .pool(CandidateSelectionPoolRequest::new(
            NonZeroUsize::new(2).expect("nonzero capacity"),
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build();
    let stage_context = context.single_with_budget(CpSolveBudget::Unbounded);
    for (last_choice, cause) in [
        (
            "first",
            CandidateSelectionTerminalCause::RepeatedPoolAssignment { rank: 0 },
        ),
        (
            "unknown",
            CandidateSelectionTerminalCause::IncompletePoolAssignment {
                expected_items: 1,
                choices: vec![constraint_solver_core::CandidateRef::new("item", "unknown")],
            },
        ),
    ] {
        let stages = ScriptedStages(VecDeque::from([
            stage(stage_context, "first", CandidateSelectionStatus::Optimal),
            stage(stage_context, "second", CandidateSelectionStatus::Optimal),
            stage(
                stage_context,
                last_choice,
                CandidateSelectionStatus::Optimal,
            ),
        ]));
        let outcome = PoolSearch::new(context, stages).solve();
        assert_eq!(
            outcome.termination(),
            &CandidateSelectionTerminationDisposition::BackendFailed
        );
        let report = outcome.into_pool_report();
        assert_eq!(report.status(), CandidateSelectionStatus::Unknown);
        assert_eq!(report.observed_count(), 2);
        assert!(
            report
                .evidence()
                .contains(&BackendEvidence::CandidateSelectionTerminalCause {
                    backend: BACKEND_SLOT,
                    cause,
                })
        );
    }
}

#[test]
fn a_stage_budget_stop_cannot_prove_optimality() {
    let problem = problem();
    let model = ValidatedCandidateModel::new(&problem).expect("three-choice model");
    let limit = Duration::from_secs(60);
    let context = CandidateSolveContext::builder()
        .index(model.index())
        .budget(CpSolveBudget::TimeLimit(limit))
        .pool(CandidateSelectionPoolRequest::new(
            NonZeroUsize::new(2).expect("nonzero capacity"),
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build();
    let stage_context = context.single_with_budget(CpSolveBudget::TimeLimit(limit));
    let stop = CandidateSelectionTerminationDisposition::Terminated(
        CandidateSelectionSearchTermination::TimeBudgetExhausted { limit },
    );
    let stages = ScriptedStages(VecDeque::from([
        stage(stage_context, "first", CandidateSelectionStatus::Optimal),
        stage(stage_context, "second", CandidateSelectionStatus::Optimal)
            .with_stop_for_test(stop.clone()),
    ]));
    let outcome = PoolSearch::new(context, stages).solve();
    assert_eq!(
        outcome.termination(),
        &CandidateSelectionTerminationDisposition::BackendFailed
    );
    let report = outcome.into_pool_report();
    assert_eq!(report.status(), CandidateSelectionStatus::Unknown);
    assert_eq!(report.observed_count(), 1);
    assert!(
        report
            .evidence()
            .contains(&BackendEvidence::CandidateSelectionTerminalCause {
                backend: BACKEND_SLOT,
                cause: CandidateSelectionTerminalCause::PoolStageStatusMismatch {
                    status: CandidateSelectionStatus::Optimal.family(),
                    stop,
                },
            })
    );
}
