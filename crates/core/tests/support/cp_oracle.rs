// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Tiny bounded brute-force oracle for checker tests.

#![allow(
    dead_code,
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "rustfmt rewrites pub(in crate) to pub(crate), while private helpers must stay test-local"
)]

use std::{collections::BTreeSet, num::NonZeroU64};

use constraint_solver_core::{
    AssignmentCheckReport, AssignmentId, CandidateRef, CheckFailure, CheckFailureKind,
    CheckInvariant, CheckTarget, CpAssignment, CpConstraint, CpModel, CpSolveReport, CpSolveStatus,
    EntityId, MultiLevelScore, check_cp_assignment,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CpOracleOptions {
    max_assignments: NonZeroU64,
}

impl CpOracleOptions {
    pub(crate) const fn assignment_limit(max_assignments: NonZeroU64) -> Self {
        Self { max_assignments }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CpOracleReport {
    status: CpSolveStatus,
    score: Option<MultiLevelScore>,
    assignments_visited: u64,
    feasible_count: u64,
}

impl CpOracleReport {
    pub(crate) const fn status(&self) -> &CpSolveStatus {
        &self.status
    }

    pub(crate) const fn score(&self) -> Option<&MultiLevelScore> {
        self.score.as_ref()
    }

    pub(crate) const fn assignments_visited(&self) -> u64 {
        self.assignments_visited
    }

    pub(crate) const fn feasible_count(&self) -> u64 {
        self.feasible_count
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CpOracleComparisonReport {
    valid: bool,
    oracle: CpOracleReport,
    assignment_check: Option<AssignmentCheckReport>,
    failures: Vec<CheckFailure>,
}

impl CpOracleComparisonReport {
    pub(crate) const fn valid(&self) -> bool {
        self.valid
    }

    pub(crate) const fn oracle_status(&self) -> &CpSolveStatus {
        self.oracle.status()
    }

    pub(crate) const fn oracle_score(&self) -> Option<&MultiLevelScore> {
        self.oracle.score()
    }

    pub(crate) const fn oracle_assignments_visited(&self) -> u64 {
        self.oracle.assignments_visited()
    }

    pub(crate) const fn oracle_feasible_count(&self) -> u64 {
        self.oracle.feasible_count()
    }

    pub(crate) const fn assignment_check(&self) -> Option<&AssignmentCheckReport> {
        self.assignment_check.as_ref()
    }

    pub(crate) fn failures(&self) -> &[CheckFailure] {
        &self.failures
    }
}

pub(crate) fn run_cp_oracle(model: &CpModel, options: CpOracleOptions) -> CpOracleReport {
    if let Err(error) = model.validate() {
        return CpOracleReport {
            status: CpSolveStatus::Unsupported {
                reason: format!("invalid model: {error}"),
            },
            score: None,
            assignments_visited: 0,
            feasible_count: 0,
        };
    }

    run_iterative_oracle(model, options.max_assignments.get())
}

pub(crate) fn check_cp_report_with_oracle(
    model: &CpModel,
    report: &CpSolveReport,
    options: CpOracleOptions,
    assignment_id_input: impl Into<AssignmentId>,
) -> CpOracleComparisonReport {
    let assignment_id = assignment_id_input.into();
    let target = CheckTarget::FiniteDomainCp {
        model: model.name.clone(),
        assignment: assignment_id.clone(),
    };
    let mut failures = Vec::new();

    push_report_shape_failures(model, report, &target, &mut failures);

    let assignment_check = report
        .assignment()
        .map(|assignment| check_cp_assignment(model, assignment, assignment_id));
    let oracle = run_cp_oracle(model, options);

    compare_status(report, &oracle, &target, &mut failures);
    compare_reported_score(report, assignment_check.as_ref(), &target, &mut failures);

    let assignment_valid = assignment_check.as_ref().is_none_or(|check| check.valid);
    CpOracleComparisonReport {
        valid: assignment_valid && failures.is_empty(),
        oracle,
        assignment_check,
        failures,
    }
}

fn run_iterative_oracle(model: &CpModel, max_assignments: u64) -> CpOracleReport {
    let mut indexes = vec![0; model.variables.len()];
    let mut best: Option<MultiLevelScore> = None;
    let mut assignments_visited: u64 = 0;
    let mut feasible_count: u64 = 0;
    let mut stopped_early = false;

    loop {
        if assignments_visited >= max_assignments {
            stopped_early = true;
            break;
        }

        let assignment = assignment_from_indexes(model, &indexes);
        assignments_visited = assignments_visited.saturating_add(1);
        if assignment_satisfies_constraints(model, &assignment) {
            feasible_count = feasible_count.saturating_add(1);
            let score = match model.score_assignment(&assignment) {
                Ok(score) => score,
                Err(error) => {
                    return CpOracleReport {
                        status: CpSolveStatus::Unsupported {
                            reason: error.to_string(),
                        },
                        score: None,
                        assignments_visited,
                        feasible_count,
                    };
                }
            };
            if best
                .as_ref()
                .is_none_or(|best_score| score.values() < best_score.values())
            {
                best = Some(score);
            }
        }

        if !advance_indexes(model, &mut indexes) {
            break;
        }
    }

    let status = match (&best, stopped_early) {
        (Some(_), true) => CpSolveStatus::Feasible,
        (Some(_), false) => CpSolveStatus::Optimal,
        (None, true) => CpSolveStatus::Unknown,
        (None, false) => CpSolveStatus::Infeasible,
    };
    CpOracleReport {
        status,
        score: best,
        assignments_visited,
        feasible_count,
    }
}

fn assignment_from_indexes(model: &CpModel, indexes: &[usize]) -> CpAssignment {
    let mut assignment = CpAssignment::default();
    for (variable, index) in model.variables.iter().zip(indexes.iter().copied()) {
        assignment.insert(variable.id.clone(), variable.domain[index]);
    }
    assignment
}

fn advance_indexes(model: &CpModel, indexes: &mut [usize]) -> bool {
    for (index, variable) in indexes.iter_mut().zip(&model.variables).rev() {
        *index += 1;
        if *index < variable.domain.len() {
            return true;
        }
        *index = 0;
    }
    false
}

fn assignment_satisfies_constraints(model: &CpModel, assignment: &CpAssignment) -> bool {
    model
        .constraints
        .iter()
        .all(|constraint| constraint_satisfied(constraint, assignment))
}

fn constraint_satisfied(constraint: &CpConstraint, assignment: &CpAssignment) -> bool {
    match constraint {
        CpConstraint::AllDifferent { variables } => {
            let mut seen = BTreeSet::new();
            for variable in variables {
                let Some(value) = assignment.get(variable) else {
                    return false;
                };
                if !seen.insert(value) {
                    return false;
                }
            }
            true
        }
        CpConstraint::EqualsConstant { variable, value } => {
            assignment.get(variable) == Some(*value)
        }
        CpConstraint::NotEqual { left, right } => assignment
            .get(left)
            .zip(assignment.get(right))
            .is_some_and(|(left_value, right_value)| left_value != right_value),
    }
}

fn push_report_shape_failures(
    model: &CpModel,
    report: &CpSolveReport,
    target: &CheckTarget,
    failures: &mut Vec<CheckFailure>,
) {
    if report.model() != model.name {
        failures.push(failure(
            target.clone(),
            CheckFailureKind::FalseStatusClaim,
            CheckInvariant::OracleStatus,
            format!(
                "backend report model {} does not match checked model {}",
                report.model(),
                model.name
            ),
        ));
    }
    match report.status() {
        CpSolveStatus::Optimal | CpSolveStatus::Feasible => {
            if report.assignment().is_none() {
                failures.push(failure(
                    target.clone(),
                    CheckFailureKind::MissingAssignment,
                    CheckInvariant::CompleteAssignment,
                    "backend report has a feasible status without an assignment",
                ));
            }
            if report.score().is_none() {
                failures.push(failure(
                    target.clone(),
                    CheckFailureKind::ScoreMismatch,
                    CheckInvariant::ReportedScore,
                    "backend report has a feasible status without a score",
                ));
            }
        }
        CpSolveStatus::Infeasible | CpSolveStatus::Unknown | CpSolveStatus::Unsupported { .. } => {
            if report.assignment().is_some() {
                failures.push(failure(
                    target.clone(),
                    CheckFailureKind::FalseStatusClaim,
                    CheckInvariant::OracleStatus,
                    "backend report has a non-feasible status with an assignment",
                ));
            }
            if report.score().is_some() {
                failures.push(failure(
                    target.clone(),
                    CheckFailureKind::ScoreMismatch,
                    CheckInvariant::ReportedScore,
                    "backend report has a non-feasible status with a score",
                ));
            }
        }
    }
}

fn compare_status(
    report: &CpSolveReport,
    oracle: &CpOracleReport,
    target: &CheckTarget,
    failures: &mut Vec<CheckFailure>,
) {
    match (&report.status(), &oracle.status) {
        (CpSolveStatus::Optimal, CpSolveStatus::Optimal) => {
            if report.score().map(|score| &score.score) != oracle.score.as_ref() {
                failures.push(failure(
                    target.clone(),
                    CheckFailureKind::FalseStatusClaim,
                    CheckInvariant::OracleStatus,
                    "backend optimal score disagrees with oracle",
                ));
            }
        }
        (CpSolveStatus::Optimal, _) => failures.push(failure(
            target.clone(),
            CheckFailureKind::FalseStatusClaim,
            CheckInvariant::OracleStatus,
            format!(
                "backend claimed optimal but oracle status is {:?}",
                oracle.status
            ),
        )),
        (CpSolveStatus::Feasible, CpSolveStatus::Infeasible) => failures.push(failure(
            target.clone(),
            CheckFailureKind::FalseStatusClaim,
            CheckInvariant::OracleStatus,
            "backend emitted feasible status for oracle-infeasible model",
        )),
        (CpSolveStatus::Infeasible, CpSolveStatus::Optimal | CpSolveStatus::Feasible) => {
            failures.push(failure(
                target.clone(),
                CheckFailureKind::FalseStatusClaim,
                CheckInvariant::OracleStatus,
                format!(
                    "backend claimed infeasible but oracle status is {:?}",
                    oracle.status
                ),
            ));
        }
        _ => {}
    }
}

fn compare_reported_score(
    report: &CpSolveReport,
    assignment_check: Option<&AssignmentCheckReport>,
    target: &CheckTarget,
    failures: &mut Vec<CheckFailure>,
) {
    let Some(check) = assignment_check else {
        return;
    };
    if report.score() != check.score.as_ref() {
        failures.push(failure(
            target.clone(),
            CheckFailureKind::ScoreMismatch,
            CheckInvariant::ReportedScore,
            "backend report score differs from independent checker score",
        ));
    }
}

fn failure(
    target: CheckTarget,
    kind: CheckFailureKind,
    invariant: CheckInvariant,
    message: impl Into<String>,
) -> CheckFailure {
    CheckFailure {
        target,
        kind,
        invariant,
        message: message.into(),
        entity_ids: Vec::<EntityId>::new(),
        candidate_refs: Vec::<CandidateRef>::new(),
    }
}
