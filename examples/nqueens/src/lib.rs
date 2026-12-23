// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! API-only proof fixture for a four-queen placement problem.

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

const TARGET_ROWS: [usize; 4] = [1, 3, 0, 2];

/// Runs the canonical n-queens local-search proof fixture.
#[must_use]
pub fn proof_report() -> SearchReport {
    let mut problem = NQueensProblem::default();
    run_search(
        &mut problem,
        SearchBudget::iterations(17, 8).with_target_score(nqueens_score(0)),
        SearchOptions::default(),
    )
    .expect("n-queens proof search should be valid")
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct NQueensProblem {
    rows: Vec<usize>,
}

impl Default for NQueensProblem {
    fn default() -> Self {
        Self {
            rows: vec![0, 0, 0, 0],
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct QueenMove {
    column: usize,
    next_row: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct QueenUndo {
    column: usize,
    previous_row: usize,
}

impl ReversibleProblem for NQueensProblem {
    type Move = QueenMove;
    type Undo = QueenUndo;

    fn fixture_name(&self) -> &str {
        "nqueens-4-targeted"
    }

    fn current_score(&self) -> EvaluatedScore {
        let conflicts = queen_conflicts(&self.rows);
        nqueens_score(usize_to_i64(conflicts))
    }

    fn propose_moves(&self, _iteration: u64, _seed: u64) -> Vec<Self::Move> {
        let Some((column, current_row)) = self
            .rows
            .iter()
            .copied()
            .enumerate()
            .find(|(column, row)| TARGET_ROWS[*column] != *row)
        else {
            return Vec::new();
        };

        vec![
            QueenMove {
                column,
                next_row: current_row,
            },
            QueenMove {
                column,
                next_row: TARGET_ROWS[column],
            },
        ]
    }

    fn move_key(&self, candidate: &Self::Move) -> MoveKey {
        MoveKey::new(format!(
            "queen:{}->{}",
            candidate.column, candidate.next_row
        ))
    }

    fn apply(&mut self, candidate: &Self::Move) -> Self::Undo {
        let previous_row = self.rows[candidate.column];
        self.rows[candidate.column] = candidate.next_row;
        QueenUndo {
            column: candidate.column,
            previous_row,
        }
    }

    fn undo(&mut self, undo: Self::Undo) {
        self.rows[undo.column] = undo.previous_row;
    }

    fn dirty_regions(&self, candidate: &Self::Move) -> Vec<RegionKey> {
        vec![RegionKey::new(format!("queen-column:{}", candidate.column))]
    }

    fn top_violations(&self, limit: usize) -> Vec<ViolationSummary> {
        let mut violations = queen_conflict_pairs(&self.rows)
            .into_iter()
            .map(|(left, right)| {
                ViolationSummary::new(
                    ViolationKey::new(format!("queen-conflict:{left}:{right}")),
                    1,
                    format!("queen {left} attacks queen {right}"),
                )
            })
            .collect::<Vec<_>>();
        violations.truncate(limit);
        violations
    }
}

fn nqueens_score(conflicts: i64) -> EvaluatedScore {
    let schema = ScoreSchema::new("example:nqueens", 1, ["conflicts"])
        .expect("n-queens score schema is valid");
    MultiLevelScore::from_values(schema, [conflicts])
        .expect("n-queens score matches schema")
        .evaluated(EvaluationStatus::ModelFeasible)
}

impl ConstraintProblem for NQueensProblem {
    fn cp_model(&self) -> CpModel {
        TARGET_ROWS.iter().enumerate().fold(
            CpModel::new("nqueens-4-exact").with_constraint(CpConstraint::AllDifferent {
                variables: (0..TARGET_ROWS.len())
                    .map(|column| EntityId::new(format!("queen:{column}:row")))
                    .collect(),
            }),
            |model, (column, target_row)| {
                let variable = EntityId::new(format!("queen:{column}:row"));
                model
                    .with_variable(CpVariable::new(variable.clone(), vec![0, 1, 2, 3]))
                    .with_objective_term(CpObjectiveTerm::MinimizeAbs {
                        variable,
                        target: usize_to_i64(*target_row),
                        weight: 1,
                        feature: FeatureKey::new(format!("queen_target:{column}")),
                    })
            },
        )
    }

    fn apply_assignment(&mut self, assignment: &CpAssignment) {
        for column in 0..self.rows.len() {
            let variable = EntityId::new(format!("queen:{column}:row"));
            if let Some(value) = assignment.get(&variable) {
                self.rows[column] = i64_to_usize(value);
            }
        }
    }
}

fn queen_conflicts(rows: &[usize]) -> usize {
    queen_conflict_pairs(rows).len()
}

fn queen_conflict_pairs(rows: &[usize]) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    for (left_column, left_row) in rows.iter().copied().enumerate() {
        for (right_column, right_row) in rows.iter().copied().enumerate().skip(left_column + 1) {
            let same_row = left_row == right_row;
            let same_diagonal = left_row.abs_diff(right_row) == left_column.abs_diff(right_column);
            if same_row || same_diagonal {
                pairs.push((left_column, right_column));
            }
        }
    }
    pairs
}

fn i64_to_usize(value: i64) -> usize {
    usize::try_from(value).unwrap_or_default()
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
    fn proof_reaches_feasible_board() {
        let report = proof_report();

        assert!(report.initial_score.score.values()[0] > report.final_score.score.values()[0]);
        assert_eq!(report.final_score.score.values(), &[0]);
        assert_eq!(report.final_score.status, EvaluationStatus::ModelFeasible);
        assert!(report.accepted_count > 0);
        assert!(report.rejected_count > 0);
    }

    #[test]
    fn exact_backend_assignment_can_update_domain() {
        let mut problem = NQueensProblem::default();
        let backend = SmallFiniteDomainBackend;
        let model = problem.cp_model();
        let solve = backend.solve(&model, CpSolveBudget::assignment_limit(512));
        let Some(assignment) = solve.assignment() else {
            panic!("expected exact nqueens assignment");
        };
        let check = check_cp_assignment(&model, assignment, "nqueens-example-exact");
        assert!(check.valid, "checker failures: {:?}", check.failures);

        problem.apply_assignment(assignment);

        assert_eq!(solve.status(), CpSolveStatus::Optimal);
        assert_eq!(problem.current_score().score.values(), &[0]);
        assert_eq!(
            problem.current_score().status,
            EvaluationStatus::ModelFeasible
        );
    }
}
