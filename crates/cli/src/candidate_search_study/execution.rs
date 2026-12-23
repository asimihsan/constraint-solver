// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0.
//
// SPDX-License-Identifier: MPL-2.0

//! Runs a selected mechanism and times only its backend calls.

use std::time::{Duration, Instant};

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend, InferencePolicy,
    branching_study::{self, BranchingStrategy},
    component_prefix_study::solve_component_prefix_for_study,
    rank_bound_study::{self, RankBoundStrategy},
};
use constraint_solver_core::{
    CandidateSelectionBackend as _, CandidateSelectionOutcome, CandidateSelectionPoolRequest,
    CandidateSelectionSolveRequest, CandidateSelectionTerminationDisposition,
    DeterministicCandidateSelectionPoolReport, ValidatedCandidateModel,
};

use super::{
    CandidateStudyError, CheckedStudy, StudyMechanism, StudyOracleVerification, StudyReport,
    StudyRun,
    reports::{check_branching, check_component, check_scored},
    verification::{check_ranked_assignments, compare_oracle, exhaustive_reference},
};

impl StudyRun<'_> {
    pub(super) fn execute(
        &self,
        mechanism: StudyMechanism,
        request: CandidateSelectionSolveRequest,
    ) -> Result<(CheckedStudy, Duration), CandidateStudyError> {
        let pool = request.pool();
        let budget = request.budget();
        match mechanism {
            StudyMechanism::Baseline | StudyMechanism::Mac => {
                let inference = if mechanism == StudyMechanism::Baseline {
                    InferencePolicy::SingletonClosure
                } else {
                    InferencePolicy::MaintainingArcConsistency
                };
                let backend = ConflictGraphCandidateSelectionBackend::with_inference(inference);
                let (outcome, elapsed) = self.repeat(request, |next_request| {
                    Ok(backend.solve_request(next_request))
                })?;
                let checked = self.check_ordinary(pool, outcome)?;
                Ok((checked, elapsed))
            }
            StudyMechanism::ComponentMerge => {
                let (report, elapsed) = self.repeat(request, |next_request| {
                    Ok(solve_component_prefix_for_study(next_request)?)
                })?;
                let checked = check_component(self, pool, report)?;
                Ok((checked, elapsed))
            }
            StudyMechanism::ScoredBranchAndBound => {
                let (report, elapsed) = self.repeat(request, |next_request| {
                    Ok(rank_bound_study::solve(
                        next_request,
                        RankBoundStrategy::BranchAndBound,
                    )?)
                })?;
                let checked = check_scored(self, pool, budget, report)?;
                Ok((checked, elapsed))
            }
            StudyMechanism::BranchingCanonical => {
                self.execute_branching(request, BranchingStrategy::Canonical)
            }
            StudyMechanism::BranchingMrv => {
                self.execute_branching(request, BranchingStrategy::MinimumRemainingValues)
            }
            StudyMechanism::BranchingEffectiveDegree => {
                self.execute_branching(request, BranchingStrategy::EffectiveDegree)
            }
            StudyMechanism::BranchingFailureWeightedDegree => {
                self.execute_branching(request, BranchingStrategy::FailureWeightedEffectiveDegree)
            }
        }
    }

    fn execute_branching(
        &self,
        request: CandidateSelectionSolveRequest,
        strategy: BranchingStrategy,
    ) -> Result<(CheckedStudy, Duration), CandidateStudyError> {
        let pool = request.pool();
        let (report, elapsed) = self.repeat(request, |next_request| {
            Ok(branching_study::solve(next_request, strategy)?)
        })?;
        Ok((check_branching(self, pool, report)?, elapsed))
    }

    fn repeat<T>(
        &self,
        request: CandidateSelectionSolveRequest,
        solve: impl Fn(CandidateSelectionSolveRequest) -> Result<T, CandidateStudyError>,
    ) -> Result<(T, Duration), CandidateStudyError> {
        let pool = request.pool();
        let budget = request.budget();
        let run_timed = |fresh_request| {
            let started = Instant::now();
            let outcome = solve(fresh_request);
            (outcome, started.elapsed())
        };
        let (first, mut elapsed) = run_timed(request);
        let mut result = first?;
        for _ in 1..self.iterations.get() {
            let repeat_request = CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(self.problem)?)
                .pool(pool)
                .budget(budget)
                .build();
            let (outcome, duration) = run_timed(repeat_request);
            result = outcome?;
            elapsed += duration;
        }
        Ok((result, elapsed))
    }

    pub(super) fn verify_against_oracle(
        &self,
        pool: CandidateSelectionPoolRequest,
        compare: impl FnOnce(
            &DeterministicCandidateSelectionPoolReport,
        ) -> Result<StudyOracleVerification, CandidateStudyError>,
    ) -> Result<StudyOracleVerification, CandidateStudyError> {
        if self.verify {
            compare(&exhaustive_reference(self.problem, pool)?)
        } else {
            Ok(StudyOracleVerification::NotRequested)
        }
    }

    fn check_ordinary(
        &self,
        pool: CandidateSelectionPoolRequest,
        outcome: CandidateSelectionOutcome,
    ) -> Result<CheckedStudy, CandidateStudyError> {
        let termination = outcome.termination().clone();
        let report = outcome.into_pool_report().deterministic_projection();
        let CandidateSelectionTerminationDisposition::Terminated(stop) = termination else {
            return Err(CandidateStudyError::Backend(Box::new(report)));
        };
        let assignment_checks = check_ranked_assignments(self.problem, &report.solutions)?;
        let oracle_verification = self.verify_against_oracle(pool, |oracle| {
            compare_oracle(self.problem, stop, &report, oracle)
        })?;
        Ok(CheckedStudy {
            report: StudyReport::Ordinary(report),
            assignment_checks,
            oracle_verification,
        })
    }
}
