// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Tiny bounded brute-force oracle for candidate-selection tests.

#![allow(
    dead_code,
    clippy::panic,
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "integration-test support is intentionally crate-local and panic-driven on invalid oracle setup"
)]

use constraint_solver_core::{
    CandidateSelectionAssignment, CandidateSelectionProblem, CpSolveStatus, MultiLevelScore,
};

use crate::exhaustive_indexes::ExhaustiveIndexAssignments;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CandidateOracleReport {
    status: CpSolveStatus,
    score: Option<MultiLevelScore>,
    feasible_count: u64,
    assignments_visited: u64,
}

impl CandidateOracleReport {
    pub(crate) const fn status(&self) -> &CpSolveStatus {
        &self.status
    }

    pub(crate) const fn score(&self) -> Option<&MultiLevelScore> {
        self.score.as_ref()
    }

    pub(crate) const fn feasible_count(&self) -> u64 {
        self.feasible_count
    }

    pub(crate) const fn assignments_visited(&self) -> u64 {
        self.assignments_visited
    }
}

pub(crate) fn run_candidate_oracle(
    problem: &CandidateSelectionProblem,
    max_assignments: u64,
) -> CandidateOracleReport {
    let cardinalities = problem
        .items
        .iter()
        .map(|item| item.candidates.len())
        .collect();
    let mut assignments = ExhaustiveIndexAssignments::new(cardinalities);
    let mut feasible_count = 0_u64;
    let mut assignments_visited = 0_u64;
    let mut best_score = None;

    while let Some(indexes) = assignments.next() {
        assert!(
            assignments_visited < max_assignments,
            "{} exceeded candidate oracle assignment limit {max_assignments}",
            problem.name
        );
        let assignment = candidate_assignment_from_indexes(problem, indexes);
        assignments_visited = assignments_visited.saturating_add(1);
        if candidate_constraints_satisfied(problem, &assignment) {
            feasible_count = feasible_count.saturating_add(1);
            let score = match problem.score_assignment(&assignment) {
                Ok(score) => score,
                Err(error) => panic!("candidate oracle scoring failed: {error}"),
            };
            if best_score
                .as_ref()
                .is_none_or(|best: &MultiLevelScore| score.values() < best.values())
            {
                best_score = Some(score);
            }
        }
    }

    CandidateOracleReport {
        status: if best_score.is_some() {
            CpSolveStatus::Optimal
        } else {
            CpSolveStatus::Infeasible
        },
        score: best_score,
        feasible_count,
        assignments_visited,
    }
}

fn candidate_assignment_from_indexes(
    problem: &CandidateSelectionProblem,
    indexes: &[usize],
) -> CandidateSelectionAssignment {
    let mut assignment = CandidateSelectionAssignment::default();
    for (item, index) in problem.items.iter().zip(indexes.iter().copied()) {
        assignment.insert(item.id.clone(), item.candidates[index].id.clone());
    }
    assignment
}

fn candidate_constraints_satisfied(
    problem: &CandidateSelectionProblem,
    assignment: &CandidateSelectionAssignment,
) -> bool {
    problem.conflicts.iter().all(|conflict| {
        !(assignment.selects(&conflict.left) && assignment.selects(&conflict.right))
    })
}
