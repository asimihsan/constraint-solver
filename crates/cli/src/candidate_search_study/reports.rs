// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_conflict_graph_backend::{
    branching_study::BranchingStudyReport,
    component_prefix_study::{ComponentPrefixMeasurement, ComponentPrefixStop},
    rank_bound_study::{RankBoundStudyReport, RankBoundStudyStop},
};
use constraint_solver_core::{
    CandidateSelectionPoolRequest, CandidateSelectionSearchWork, CpSolveBudget,
    DeterministicCandidateSelectionPoolReport, ExhaustedSearchCycleLimit, SearchCycleLimits,
};
use serde::Serialize;

use super::{
    CandidateStudyError, CheckedStudy, StudyOracleVerification, StudyRun,
    verification::{canonical_goal_threshold, check_assignment, check_ranked_assignments},
};

#[path = "reports/branching.rs"]
mod branching;
pub(super) use branching::check_branching;

/// Timing-free study evidence carried under the result's request mechanism.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum StudyReport {
    /// Ordinary solver evidence for singleton closure or MAC.
    Ordinary(DeterministicCandidateSelectionPoolReport),
    /// Canonical component evidence with its own stop and merge work.
    Component(ComponentPrefixMeasurement),
    /// Scored search evidence with its own stop and rank-bound work.
    Scored(RankBoundStudyReport),
    /// Full canonical single-result branching proof and its first-feasible diagnostic.
    Branching(BranchingStudyReport),
}

pub(super) fn check_component(
    study: &StudyRun<'_>,
    pool: CandidateSelectionPoolRequest,
    report: ComponentPrefixMeasurement,
) -> Result<CheckedStudy, CandidateStudyError> {
    let assignment_checks = report
        .assignments
        .iter()
        .enumerate()
        .map(|(index, assignment)| {
            let rank = u64::try_from(index)
                .map_err(|_source| CandidateStudyError::ComponentRank(index))?;
            // This mechanism publishes raw unscored assignments. The check
            // supplies their exact score from the original, cost-free model.
            check_assignment(study.problem, assignment, rank, None)
        })
        .collect::<Result<_, _>>()?;
    let oracle_verification =
        study.verify_against_oracle(pool, |oracle| verify_component(pool, &report, oracle))?;
    Ok(CheckedStudy {
        report: StudyReport::Component(report),
        assignment_checks,
        oracle_verification,
    })
}

fn verify_component(
    pool: CandidateSelectionPoolRequest,
    report: &ComponentPrefixMeasurement,
    oracle: &DeterministicCandidateSelectionPoolReport,
) -> Result<StudyOracleVerification, CandidateStudyError> {
    let observed = report.merge_work.heap_pops;
    let total = oracle.observed_solutions;
    let capacity = pool.capacity().get();
    let goal = canonical_goal_threshold(capacity);
    let proven_count = match report.stop {
        ComponentPrefixStop::Exhausted if goal.is_none_or(|threshold| total < threshold) => {
            Some(total)
        }
        ComponentPrefixStop::FirstAssignment if capacity == 1 && total >= capacity => {
            Some(capacity)
        }
        ComponentPrefixStop::OmittedAssignment if capacity > 1 => {
            goal.filter(|threshold| *threshold <= total)
        }
        ComponentPrefixStop::Exhausted
        | ComponentPrefixStop::FirstAssignment
        | ComponentPrefixStop::OmittedAssignment => None,
    };
    let exact_assignments = report
        .assignments
        .iter()
        .eq(oracle.solutions.iter().map(|solution| &solution.assignment));
    if proven_count.is_some_and(|count| usize::try_from(observed) == Ok(count)) && exact_assignments
    {
        Ok(StudyOracleVerification::ExactResults)
    } else {
        Err(CandidateStudyError::ComponentProof {
            stop: report.stop,
            observed,
            total,
        })
    }
}

pub(super) fn check_scored(
    study: &StudyRun<'_>,
    pool: CandidateSelectionPoolRequest,
    budget: CpSolveBudget,
    report: RankBoundStudyReport,
) -> Result<CheckedStudy, CandidateStudyError> {
    if !scored_budget_matches(budget, report.stop, &report.traversal_work) {
        return Err(CandidateStudyError::ScoredBudget {
            budget,
            report: Box::new(report),
        });
    }
    let assignment_checks = check_ranked_assignments(study.problem, &report.solutions)?;
    let oracle_verification =
        study.verify_against_oracle(pool, |oracle| verify_scored(pool, &report, oracle))?;
    Ok(CheckedStudy {
        report: StudyReport::Scored(report),
        assignment_checks,
        oracle_verification,
    })
}

fn scored_budget_matches(
    budget: CpSolveBudget,
    stop: RankBoundStudyStop,
    work: &CandidateSelectionSearchWork,
) -> bool {
    use ExhaustedSearchCycleLimit::{Branching, Propagation, Total};
    use RankBoundStudyStop::{AssignmentBudgetExhausted, SearchCycleBudgetExhausted};

    let completed = matches!(
        stop,
        RankBoundStudyStop::FrontierExhausted | RankBoundStudyStop::RankBoundProved
    );
    let branching_used = work.branching_cycles;
    let propagation_used = work.propagation_cycles;
    match budget {
        CpSolveBudget::Unbounded => completed,
        CpSolveBudget::AssignmentLimit(limit) => {
            let visited = work.completed_assignments;
            visited <= limit.get()
                && (completed
                    || (stop == AssignmentBudgetExhausted(limit) && visited == limit.get()))
        }
        CpSolveBudget::SearchCycleLimit(SearchCycleLimits::Total(limit)) => branching_used
            .checked_add(propagation_used)
            .is_some_and(|used| {
                used <= limit.get()
                    && (completed
                        || (stop == SearchCycleBudgetExhausted(Total(limit))
                            && used == limit.get()))
            }),
        CpSolveBudget::SearchCycleLimit(SearchCycleLimits::Split {
            branching,
            propagation,
        }) => {
            branching_used <= branching.get()
                && propagation_used <= propagation.get()
                && (completed
                    || (stop == SearchCycleBudgetExhausted(Branching(branching))
                        && branching_used == branching.get())
                    || (stop == SearchCycleBudgetExhausted(Propagation(propagation))
                        && propagation_used == propagation.get()))
        }
        CpSolveBudget::TimeLimit(_) => false,
    }
}

fn verify_scored(
    pool: CandidateSelectionPoolRequest,
    report: &RankBoundStudyReport,
    oracle: &DeterministicCandidateSelectionPoolReport,
) -> Result<StudyOracleVerification, CandidateStudyError> {
    use RankBoundStudyStop::{
        AssignmentBudgetExhausted, FrontierExhausted, RankBoundProved, SearchCycleBudgetExhausted,
    };

    let total = oracle.observed_solutions;
    let capacity = pool.capacity().get();
    let observed = report.traversal_work.completed_assignments;
    let verified = usize::try_from(observed).ok().and_then(|count| {
        if count > total || report.solutions.len() != count.min(capacity) {
            return None;
        }
        match report.stop {
            FrontierExhausted
                if count == total
                    && report.bound_work.pruned_subtrees == 0
                    && report.solutions == oracle.solutions =>
            {
                Some(StudyOracleVerification::ExactResults)
            }
            RankBoundProved
                if canonical_goal_threshold(capacity).is_some_and(|minimum| count >= minimum)
                    && report.bound_work.pruned_subtrees > 0
                    && report.solutions == oracle.solutions =>
            {
                Some(StudyOracleVerification::ExactRankedPool)
            }
            AssignmentBudgetExhausted(_) if count < total => {
                Some(StudyOracleVerification::BudgetStopOnly)
            }
            SearchCycleBudgetExhausted(_) => Some(StudyOracleVerification::BudgetStopOnly),
            FrontierExhausted | RankBoundProved | AssignmentBudgetExhausted(_) => None,
        }
    });
    verified.ok_or(CandidateStudyError::ScoredProof {
        stop: report.stop,
        observed,
        total,
    })
}

#[cfg(test)]
mod tests {
    use std::num::{NonZeroU64, NonZeroUsize};

    use constraint_solver_conflict_graph_backend::rank_bound_study::RankBoundWork;
    use constraint_solver_core::{CandidateSelectionPoolPolicy, CandidateSelectionProblem};

    use super::*;

    #[test]
    fn scored_stop_requires_the_granted_operand_and_its_charged_work() {
        use ExhaustedSearchCycleLimit::{Branching, Propagation, Total};
        use RankBoundStudyStop::{
            AssignmentBudgetExhausted as Assignments, FrontierExhausted,
            SearchCycleBudgetExhausted as Cycles,
        };

        let one = NonZeroU64::MIN;
        let two = one.saturating_add(1);
        let three = two.saturating_add(1);
        let total = CpSolveBudget::search_cycle_limit(two);
        let split = CpSolveBudget::split_search_cycle_limit(one, two);
        let assignments = CpSolveBudget::AssignmentLimit(two);
        let problem = CandidateSelectionProblem::new("budget-report-control");
        let study = StudyRun {
            problem: &problem,
            iterations: one,
            verify: false,
        };
        let pool = CandidateSelectionPoolRequest::new(
            NonZeroUsize::MIN,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        );
        for (budget, stop, branching, propagation, visited, admitted) in [
            (total, Cycles(Total(two)), 1, 1, 0, true),
            (total, Cycles(Total(one)), 1, 1, 0, false),
            (total, Cycles(Total(two)), 0, 1, 0, false),
            (total, FrontierExhausted, 1, 1, 0, true),
            (total, FrontierExhausted, u64::MAX, 1, 0, false),
            (split, Cycles(Branching(one)), 1, 1, 0, true),
            (split, Cycles(Propagation(two)), 1, 2, 0, true),
            (split, Cycles(Propagation(two)), 1, 1, 0, false),
            (split, Cycles(Branching(two)), 1, 1, 0, false),
            (split, Cycles(Branching(one)), 1, 3, 0, false),
            (split, Cycles(Total(three)), 1, 2, 0, false),
            (assignments, Assignments(two), 0, 0, 2, true),
            (assignments, Assignments(two), 0, 0, 1, false),
            (assignments, Assignments(three), 0, 0, 2, false),
            (assignments, FrontierExhausted, 0, 0, 3, false),
            (CpSolveBudget::Unbounded, Assignments(two), 0, 0, 2, false),
        ] {
            let report = RankBoundStudyReport {
                stop,
                solutions: Vec::new(),
                traversal_work: CandidateSelectionSearchWork::builder()
                    .branching_cycles(branching)
                    .propagation_cycles(propagation)
                    .completed_assignments(visited)
                    .build(),
                bound_work: RankBoundWork::default(),
            };
            let result = check_scored(&study, pool, budget, report);
            if admitted {
                let _checked = result.expect("reported stop matches its requested budget and work");
            } else {
                assert!(matches!(
                    result,
                    Err(CandidateStudyError::ScoredBudget { budget: granted, report: refused })
                        if granted == budget && refused.stop == stop
                ));
            }
        }
    }
}
