// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Checks a complete branching proof and its separate first-feasible diagnostic.

use constraint_solver_conflict_graph_backend::branching_study::{
    BranchingStudyProof, BranchingStudyReport, FirstFeasibleLeaf,
};
use constraint_solver_core::{
    AssignmentCheckReport, CandidateSelectionPoolRequest, CandidateSelectionProblem,
    DeterministicCandidateSelectionPoolReport, check_candidate_selection_assignment,
};

use crate::candidate_search_study::{
    CandidateStudyError, CheckedStudy, StudyOracleVerification, StudyReport, StudyRun,
    verification::check_assignment,
};

pub(in crate::candidate_search_study) fn check_branching(
    study: &StudyRun<'_>,
    pool: CandidateSelectionPoolRequest,
    report: BranchingStudyReport,
) -> Result<CheckedStudy, CandidateStudyError> {
    let work = &report.traversal_work;
    let assignment_checks = match (&report.proof, &report.first_feasible) {
        (BranchingStudyProof::FrontierOptimal(best), Some(first))
            if work.completed_assignments > 0
                && best.rank == 0
                && first.branching_cycles <= work.branching_cycles
                && first.propagation_cycles <= work.propagation_cycles =>
        {
            vec![
                check_assignment(
                    study.problem,
                    &best.assignment,
                    best.rank,
                    Some(&best.score),
                )?,
                check_first_leaf(study.problem, first)?,
            ]
        }
        (
            BranchingStudyProof::PreparationInfeasible | BranchingStudyProof::FrontierInfeasible,
            None,
        ) if work.completed_assignments == 0 => Vec::new(),
        _ => return Err(CandidateStudyError::BranchingResult(Box::new(report))),
    };
    let oracle_verification =
        study.verify_against_oracle(pool, |oracle| compare_branching(&report, oracle))?;
    Ok(CheckedStudy {
        report: StudyReport::Branching(report),
        assignment_checks,
        oracle_verification,
    })
}

fn check_first_leaf(
    problem: &CandidateSelectionProblem,
    first: &FirstFeasibleLeaf,
) -> Result<AssignmentCheckReport, CandidateStudyError> {
    let checked = check_candidate_selection_assignment(
        problem,
        &first.assignment,
        format!("{}/first-feasible", problem.name),
    );
    let cost = checked
        .score
        .as_ref()
        .and_then(|score| score.score.values().get(1).copied())
        .map(i128::from);
    if checked.valid && cost == Some(first.cost) {
        Ok(checked)
    } else {
        Err(CandidateStudyError::FirstFeasible {
            cost: first.cost,
            checked: Box::new(checked),
        })
    }
}

fn compare_branching(
    report: &BranchingStudyReport,
    oracle: &DeterministicCandidateSelectionPoolReport,
) -> Result<StudyOracleVerification, CandidateStudyError> {
    let equal_results = match &report.proof {
        BranchingStudyProof::FrontierOptimal(best) => {
            oracle.solutions.as_slice() == std::slice::from_ref(best.as_ref())
        }
        BranchingStudyProof::PreparationInfeasible | BranchingStudyProof::FrontierInfeasible => {
            oracle.solutions.is_empty()
        }
    };
    if equal_results
        && usize::try_from(report.traversal_work.completed_assignments)
            == Ok(oracle.observed_solutions)
    {
        Ok(StudyOracleVerification::ExactResults)
    } else {
        Err(CandidateStudyError::BranchingOracle {
            report: Box::new(report.clone()),
            total: oracle.observed_solutions,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::num::{NonZeroU64, NonZeroUsize};

    use constraint_solver_conflict_graph_backend::branching_study::{BranchingStrategy, solve};
    use constraint_solver_core::{
        CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionPoolPolicy,
        CandidateSelectionSolveRequest, CpSolveBudget, ValidatedCandidateModel,
    };

    use super::*;

    #[test]
    fn first_leaf_cost_and_full_count_are_verified_separately() {
        let problem = CandidateSelectionProblem::new("two feasible leaves").with_item(
            CandidateSelectionItem::new(
                "item",
                ["a", "b"]
                    .into_iter()
                    .map(CandidateSelectionCandidate::new)
                    .collect(),
            ),
        );
        let study = StudyRun {
            problem: &problem,
            iterations: NonZeroU64::MIN,
            verify: true,
        };
        let pool = CandidateSelectionPoolRequest::new(
            NonZeroUsize::MIN,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        );
        let request = CandidateSelectionSolveRequest::builder()
            .model(ValidatedCandidateModel::new(&problem).expect("valid fixture"))
            .pool(pool)
            .budget(CpSolveBudget::Unbounded)
            .build();
        let proof =
            solve(request, BranchingStrategy::MinimumRemainingValues).expect("complete proof");
        let mut wrong_cost = proof.clone();
        wrong_cost
            .first_feasible
            .as_mut()
            .expect("first diagnostic")
            .cost = 1;
        assert!(matches!(
            check_branching(&study, pool, wrong_cost),
            Err(CandidateStudyError::FirstFeasible { cost: 1, checked }) if checked.valid
        ));

        let mut wrong_count = proof;
        wrong_count.traversal_work.completed_assignments = 1;
        assert!(matches!(
            check_branching(&study, pool, wrong_count),
            Err(CandidateStudyError::BranchingOracle { total: 2, .. })
        ));
    }
}
