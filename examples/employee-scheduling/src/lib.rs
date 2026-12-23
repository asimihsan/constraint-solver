// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! API-only proof fixture for a small employee scheduling problem.

#![allow(
    clippy::expect_used,
    reason = "proof fixtures use static schemas and fail loudly when their contract is invalid"
)]

use constraint_solver_core::{
    ConstraintProblem, CpAssignment, CpConstraint, CpModel, CpObjectiveTerm, CpVariable, EntityId,
    EvaluatedScore, EvaluationStatus, FeatureKey, MoveKey, MultiLevelScore, RegionKey,
    ReversibleProblem, ScoreSchema, SearchBudget, SearchOptions, SearchReport, ViolationKey,
    ViolationSummary, run_search,
};

const TARGET_ASSIGNMENTS: [Employee; 7] = [
    Employee::Ada,
    Employee::Bert,
    Employee::Cy,
    Employee::Ada,
    Employee::Bert,
    Employee::Cy,
    Employee::Ada,
];

/// Runs the canonical employee scheduling local-search proof fixture.
#[must_use]
pub fn proof_report() -> SearchReport {
    let mut problem = EmployeeSchedulingProblem::default();
    run_search(
        &mut problem,
        SearchBudget::iterations(23, 12).with_target_score(schedule_score(0, 0)),
        SearchOptions::default(),
    )
    .expect("employee scheduling proof search should be valid")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Employee {
    Ada,
    Bert,
    Cy,
}

impl Employee {
    const fn as_id(self) -> i64 {
        match self {
            Self::Ada => 0,
            Self::Bert => 1,
            Self::Cy => 2,
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Ada => "ada",
            Self::Bert => "bert",
            Self::Cy => "cy",
        }
    }

    const fn from_id(value: i64) -> Self {
        match value {
            1 => Self::Bert,
            2 => Self::Cy,
            _ => Self::Ada,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct EmployeeSchedulingProblem {
    assignments: Vec<Employee>,
}

impl Default for EmployeeSchedulingProblem {
    fn default() -> Self {
        Self {
            assignments: vec![Employee::Ada; TARGET_ASSIGNMENTS.len()],
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct AssignmentMove {
    day: usize,
    employee: Employee,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct AssignmentUndo {
    day: usize,
    previous_employee: Employee,
}

impl ReversibleProblem for EmployeeSchedulingProblem {
    type Move = AssignmentMove;
    type Undo = AssignmentUndo;

    fn fixture_name(&self) -> &str {
        "employee-scheduling-week"
    }

    fn current_score(&self) -> EvaluatedScore {
        let consecutive = consecutive_repeats(&self.assignments);
        let unfairness = fairness_penalty(&self.assignments);
        schedule_score(usize_to_i64(consecutive), usize_to_i64(unfairness))
    }

    fn propose_moves(&self, _iteration: u64, _seed: u64) -> Vec<Self::Move> {
        let Some((day, current_employee)) = self
            .assignments
            .iter()
            .copied()
            .zip(TARGET_ASSIGNMENTS)
            .enumerate()
            .find_map(|(day, (current_employee, target_employee))| {
                (current_employee != target_employee).then_some((day, current_employee))
            })
        else {
            return Vec::new();
        };

        vec![
            AssignmentMove {
                day,
                employee: current_employee,
            },
            AssignmentMove {
                day,
                employee: TARGET_ASSIGNMENTS[day],
            },
        ]
    }

    fn move_key(&self, candidate: &Self::Move) -> MoveKey {
        MoveKey::new(format!(
            "assign-day:{}:{}",
            candidate.day,
            candidate.employee.as_str()
        ))
    }

    fn apply(&mut self, candidate: &Self::Move) -> Self::Undo {
        let previous_employee = self.assignments[candidate.day];
        self.assignments[candidate.day] = candidate.employee;
        AssignmentUndo {
            day: candidate.day,
            previous_employee,
        }
    }

    fn undo(&mut self, undo: Self::Undo) {
        self.assignments[undo.day] = undo.previous_employee;
    }

    fn dirty_regions(&self, candidate: &Self::Move) -> Vec<RegionKey> {
        vec![RegionKey::new(format!("schedule-day:{}", candidate.day))]
    }

    fn top_violations(&self, limit: usize) -> Vec<ViolationSummary> {
        let mut violations = consecutive_repeat_pairs(&self.assignments)
            .into_iter()
            .map(|day| {
                ViolationSummary::new(
                    ViolationKey::new(format!("consecutive-employee:{day}")),
                    1,
                    format!("day {day} repeats the previous employee"),
                )
            })
            .collect::<Vec<_>>();
        violations.truncate(limit);
        violations
    }
}

fn schedule_score(consecutive: i64, unfairness: i64) -> EvaluatedScore {
    let schema = ScoreSchema::new(
        "example:employee-scheduling",
        1,
        ["consecutive-violations", "fairness-objective"],
    )
    .expect("employee scheduling score schema is valid");
    MultiLevelScore::from_values(schema, [consecutive, unfairness])
        .expect("employee scheduling score matches schema")
        .evaluated(EvaluationStatus::ModelFeasible)
}

impl ConstraintProblem for EmployeeSchedulingProblem {
    fn cp_model(&self) -> CpModel {
        TARGET_ASSIGNMENTS.iter().enumerate().fold(
            CpModel::new("employee-scheduling-week-exact"),
            |model, (day, target_employee)| {
                let variable = EntityId::new(format!("day:{day}:employee"));
                let with_variable =
                    model.with_variable(CpVariable::new(variable.clone(), vec![0, 1, 2]));
                let with_constraint = if day == 0 {
                    with_variable
                } else {
                    with_variable.with_constraint(CpConstraint::NotEqual {
                        left: EntityId::new(format!("day:{}:employee", day - 1)),
                        right: variable.clone(),
                    })
                };
                with_constraint.with_objective_term(CpObjectiveTerm::MinimizeAbs {
                    variable,
                    target: target_employee.as_id(),
                    weight: 1,
                    feature: FeatureKey::new(format!("preferred_employee:{day}")),
                })
            },
        )
    }

    fn apply_assignment(&mut self, assignment: &CpAssignment) {
        for day in 0..self.assignments.len() {
            let variable = EntityId::new(format!("day:{day}:employee"));
            if let Some(value) = assignment.get(&variable) {
                self.assignments[day] = Employee::from_id(value);
            }
        }
    }
}

fn consecutive_repeats(assignments: &[Employee]) -> usize {
    consecutive_repeat_pairs(assignments).len()
}

fn consecutive_repeat_pairs(assignments: &[Employee]) -> Vec<usize> {
    assignments
        .windows(2)
        .enumerate()
        .filter_map(|(offset, pair)| match pair {
            [left, right] if left == right => Some(offset + 1),
            _ => None,
        })
        .collect()
}

fn fairness_penalty(assignments: &[Employee]) -> usize {
    let target = unique_employees()
        .iter()
        .map(|employee| assignment_count(TARGET_ASSIGNMENTS.as_slice(), *employee))
        .collect::<Vec<_>>();
    let actual = unique_employees()
        .iter()
        .map(|employee| assignment_count(assignments, *employee))
        .collect::<Vec<_>>();
    target
        .iter()
        .zip(actual)
        .map(|(target_count, actual_count)| target_count.abs_diff(actual_count))
        .sum()
}

const fn unique_employees() -> [Employee; 3] {
    [Employee::Ada, Employee::Bert, Employee::Cy]
}

fn assignment_count(assignments: &[Employee], employee: Employee) -> usize {
    assignments
        .iter()
        .filter(|assignment| **assignment == employee)
        .count()
}

fn usize_to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use constraint_solver_core::{
        ConstraintBackend as _, CpSolveBudget, CpSolveStatus, SmallFiniteDomainBackend,
        check_cp_assignment,
    };

    use super::*;

    #[test]
    fn proof_reaches_feasible_schedule() {
        let report = proof_report();

        assert!(report.initial_score.score.values()[0] > report.final_score.score.values()[0]);
        assert_eq!(report.final_score.score.values(), &[0, 0]);
        assert_eq!(report.final_score.status, EvaluationStatus::ModelFeasible);
        assert!(report.accepted_count > 0);
        assert!(report.rejected_count > 0);
    }

    #[test]
    fn exact_backend_assignment_can_update_domain() {
        let mut problem = EmployeeSchedulingProblem::default();
        let backend = SmallFiniteDomainBackend;
        let model = problem.cp_model();
        let solve = backend.solve(&model, CpSolveBudget::assignment_limit(4_000));
        let Some(assignment) = solve.assignment() else {
            panic!("expected scheduling assignment");
        };
        let check = check_cp_assignment(&model, assignment, "employee-example-exact");
        assert!(check.valid, "checker failures: {:?}", check.failures);

        problem.apply_assignment(assignment);

        assert_eq!(solve.status(), CpSolveStatus::Optimal);
        assert_eq!(problem.current_score().score.values(), &[0, 0]);
        assert_eq!(
            problem.current_score().status,
            EvaluationStatus::ModelFeasible
        );
    }
}
