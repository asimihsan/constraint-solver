// SPDX-License-Identifier: MPL-2.0

//! Bounded Boolean formulas for the exact-one conflict graph backend.

mod direct;
mod proof;
#[cfg(any(test, feature = "clause-learning-profile"))]
pub use direct::LearningPhaseWork;
pub use direct::{
    DirectClauseAnswer, DirectClauseWork, LearningAnswer, LearningLimits, LearningMode,
    LearningProof, LearningStop, ProofRecordingLimits,
};
pub use proof::{ProofCheck, ProofError, ProofLimits};

use crate::ConflictGraphCandidateSelectionBackend;
use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionAssignment, CandidateSelectionBackend,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionProblem,
    CandidateSelectionReport, CandidateSelectionSolveRequest, CandidateSelectionStatus,
    CandidateSelectionTerminationDisposition, CpSolveBudget, ValidatedCandidateModel,
};

/// Limits on preparation work before the backend starts search.
#[derive(Clone, Copy, Debug)]
pub struct ClauseLimits {
    pub variables: usize,
    pub clauses: usize,
    pub literal_occurrences: usize,
    pub clause_width: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ClauseError {
    #[error("Boolean formula exceeds its {0} limit")]
    Limit(&'static str),
    #[error("literal {0} is outside the declared Boolean variable range")]
    InvalidLiteral(i32),
}

/// Boolean result independent of the exact-one assignment representation.
#[derive(Debug, PartialEq, Eq)]
pub enum BooleanVerdict {
    Sat(Vec<bool>),
    Unsat,
    Unknown,
    Unsupported,
}

/// Search termination is absent when an empty input clause immediately proves UNSAT.
#[derive(Debug)]
pub struct BooleanAnswer {
    pub verdict: BooleanVerdict,
    pub termination: Option<CandidateSelectionTerminationDisposition>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Literal {
    variable: usize,
    positive: bool,
}

/// A size-bounded formula with validated, nonzero signed literals.
#[derive(Debug)]
pub struct BooleanFormula {
    variables: usize,
    clauses: Vec<Vec<Literal>>,
    literal_occurrences: usize,
}

impl BooleanFormula {
    /// Copy signed clauses after validating size and variable references.
    /// Callers should choose caps that fit their preparation budget.
    pub fn new(
        variables: usize,
        clauses: &[Vec<i32>],
        limits: ClauseLimits,
    ) -> Result<Self, ClauseError> {
        if variables > limits.variables || variables > i32::MAX as usize {
            return Err(ClauseError::Limit("variable"));
        }
        if clauses.len() > limits.clauses {
            return Err(ClauseError::Limit("clause"));
        }
        let mut literal_occurrences = 0usize;
        for clause in clauses {
            if clause.len() > limits.clause_width {
                return Err(ClauseError::Limit("clause width"));
            }
            literal_occurrences = literal_occurrences
                .checked_add(clause.len())
                .filter(|&count| count <= limits.literal_occurrences)
                .ok_or(ClauseError::Limit("literal occurrence"))?;
            for &signed in clause {
                let variable = signed.unsigned_abs() as usize;
                if variable == 0 || variable > variables {
                    return Err(ClauseError::InvalidLiteral(signed));
                }
            }
        }
        let clauses = clauses
            .iter()
            .map(|clause| {
                clause
                    .iter()
                    .map(|&signed| Literal {
                        variable: signed.unsigned_abs() as usize - 1,
                        positive: signed > 0,
                    })
                    .collect()
            })
            .collect();
        Ok(Self {
            variables,
            clauses,
            literal_occurrences,
        })
    }

    /// Solve this bounded formula with the owned conflict graph backend.
    pub fn solve(&self, budget: CpSolveBudget) -> Result<BooleanAnswer, String> {
        let Some(problem) = self.candidate_problem() else {
            return Ok(BooleanAnswer {
                verdict: BooleanVerdict::Unsat,
                termination: None,
            });
        };
        let request = CandidateSelectionSolveRequest::builder()
            .model(ValidatedCandidateModel::new(&problem).map_err(|error| error.to_string())?)
            .budget(budget)
            .build();
        let outcome = ConflictGraphCandidateSelectionBackend.solve_request(request);
        let termination = Some(outcome.termination().clone());
        let verdict = self.project_report(&outcome.into_report())?;
        Ok(BooleanAnswer {
            verdict,
            termination,
        })
    }

    fn project_report(
        &self,
        report: &CandidateSelectionReport,
    ) -> Result<BooleanVerdict, &'static str> {
        let assignment = report
            .assignment()
            .map(|candidate| self.decode(candidate))
            .transpose()?;
        match (report.status(), assignment) {
            (
                CandidateSelectionStatus::Optimal | CandidateSelectionStatus::Feasible,
                Some(bits),
            ) => {
                if self.satisfies(&bits) {
                    Ok(BooleanVerdict::Sat(bits))
                } else {
                    Err("solver witness violates an input clause")
                }
            }
            (CandidateSelectionStatus::Infeasible, None) => Ok(BooleanVerdict::Unsat),
            (CandidateSelectionStatus::Unknown, None) => Ok(BooleanVerdict::Unknown),
            (CandidateSelectionStatus::Unsupported { .. }, None) => Ok(BooleanVerdict::Unsupported),
            _ => Err("backend status disagrees with assignment availability"),
        }
    }

    /// Count signed literals, including duplicate occurrences.
    pub fn literal_occurrences(&self) -> usize {
        self.literal_occurrences
    }

    /// Prepare the exact-one representation. An empty clause proves UNSAT.
    pub fn candidate_problem(&self) -> Option<CandidateSelectionProblem> {
        lower(self.variables, &self.clauses)
    }

    /// Evaluate every clause against a complete Boolean assignment.
    pub fn satisfies(&self, assignment: &[bool]) -> bool {
        assignment.len() == self.variables && satisfies(&self.clauses, assignment)
    }

    /// Recover the Boolean projection from an exact-one backend assignment.
    pub fn decode(
        &self,
        assignment: &CandidateSelectionAssignment,
    ) -> Result<Vec<bool>, &'static str> {
        decode(self.variables, assignment)
    }
}

fn variable_id(variable: usize) -> String {
    format!("variable-{variable}")
}

fn lower(variables: usize, clauses: &[Vec<Literal>]) -> Option<CandidateSelectionProblem> {
    // A zero-candidate item is malformed in this backend contract. An empty
    // Boolean clause instead proves the formula unsatisfiable immediately.
    if clauses.iter().any(Vec::is_empty) {
        return None;
    }
    let variable_items = (0..variables).map(|variable| {
        CandidateSelectionItem::new(
            variable_id(variable),
            ["false", "true"]
                .map(CandidateSelectionCandidate::new)
                .into(),
        )
    });
    let mut model = CandidateSelectionProblem::new("bounded clauses").with_items(variable_items);
    for (clause_index, clause) in clauses.iter().enumerate() {
        let item = format!("clause-{clause_index}");
        let candidates = (0..clause.len())
            .map(|position| CandidateSelectionCandidate::new(format!("literal-{position}")))
            .collect();
        model = model.with_item(CandidateSelectionItem::new(item.clone(), candidates));
        model = model.with_conflicts(clause.iter().enumerate().map(|(position, literal)| {
            // Choosing this literal as the clause's witness conflicts with its
            // falsifying Boolean value. Different choices can witness one model.
            CandidateConflict::new(
                CandidateRef::new(item.clone(), format!("literal-{position}")),
                CandidateRef::new(
                    variable_id(literal.variable),
                    if literal.positive { "false" } else { "true" },
                ),
            )
        }));
    }
    Some(model)
}

fn satisfies(clauses: &[Vec<Literal>], assignment: &[bool]) -> bool {
    clauses.iter().all(|clause| {
        clause
            .iter()
            .any(|literal| assignment[literal.variable] == literal.positive)
    })
}

fn decode(
    variables: usize,
    assignment: &CandidateSelectionAssignment,
) -> Result<Vec<bool>, &'static str> {
    (0..variables)
        .map(|variable| {
            let selected = assignment
                .get(&variable_id(variable))
                .ok_or("missing Boolean choice")?;
            match selected.as_ref() {
                "false" => Ok(false),
                "true" => Ok(true),
                _ => Err("unknown Boolean choice"),
            }
        })
        .collect()
}
