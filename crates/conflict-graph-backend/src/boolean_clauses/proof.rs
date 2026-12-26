// SPDX-License-Identifier: MPL-2.0

//! Independent reverse unit propagation over a bounded, addition-only proof.

use super::{BooleanFormula, Literal};

#[derive(Clone, Copy, Debug)]
pub struct ProofLimits {
    pub work: u64,
    pub clauses: usize,
    pub literal_occurrences: usize,
    pub clause_width: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProofCheck {
    pub work: u64,
    pub clauses: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProofError {
    #[error("proof must end with exactly one empty clause")]
    MissingFinalContradiction,
    #[error("proof clause {clause} refers to an invalid literal {literal}")]
    InvalidLiteral { clause: usize, literal: i32 },
    #[error("proof clause {clause} does not follow by reverse unit propagation")]
    InvalidDerivation { clause: usize },
    #[error("proof exceeds its {0} limit")]
    Limit(&'static str),
    #[error("proof check exceeded its work limit after {work} units")]
    Cutoff { work: u64 },
}

impl BooleanFormula {
    /// Check each clause from the original formula and earlier verified
    /// additions. The final empty clause must itself pass the same check.
    pub fn check_rup(
        &self,
        proof: &[Vec<i32>],
        limits: ProofLimits,
    ) -> Result<ProofCheck, ProofError> {
        if proof.len() > limits.clauses {
            return Err(ProofError::Limit("clause count"));
        }
        if !proof.last().is_some_and(Vec::is_empty) {
            return Err(ProofError::MissingFinalContradiction);
        }
        let mut work = Work {
            remaining: limits.work,
            initial: limits.work,
        };
        let mut literals = 0_usize;
        let mut accepted = Vec::new();
        for (clause, addition) in proof.iter().enumerate() {
            work.charge(1)?;
            if addition.is_empty() && clause + 1 != proof.len() {
                return Err(ProofError::MissingFinalContradiction);
            }
            if addition.len() > limits.clause_width {
                return Err(ProofError::Limit("clause width"));
            }
            literals = literals
                .checked_add(addition.len())
                .filter(|&total| total <= limits.literal_occurrences)
                .ok_or(ProofError::Limit("literal count"))?;
            let mut candidate = Vec::new();
            for &literal in addition {
                work.charge(1)?;
                let variable = literal.unsigned_abs() as usize;
                if variable == 0 || variable > self.variables {
                    return Err(ProofError::InvalidLiteral { clause, literal });
                }
                candidate.push(Literal {
                    variable: variable - 1,
                    positive: literal > 0,
                });
            }
            work.charge(self.variables as u64)?;
            if !conflicts(self, &accepted, &candidate, &mut work)? {
                return Err(ProofError::InvalidDerivation { clause });
            }
            accepted.push(candidate);
        }
        Ok(ProofCheck {
            work: work.used(),
            clauses: proof.len(),
        })
    }
}

struct Work {
    initial: u64,
    remaining: u64,
}

impl Work {
    fn used(&self) -> u64 {
        self.initial - self.remaining
    }

    fn charge(&mut self, count: u64) -> Result<(), ProofError> {
        self.remaining = self
            .remaining
            .checked_sub(count)
            .ok_or_else(|| ProofError::Cutoff { work: self.used() })?;
        Ok(())
    }
}

fn conflicts(
    formula: &BooleanFormula,
    accepted: &[Vec<Literal>],
    addition: &[Literal],
    work: &mut Work,
) -> Result<bool, ProofError> {
    let mut assignment = vec![None; formula.variables];
    for &literal in addition {
        work.charge(1)?;
        let slot = &mut assignment[literal.variable];
        if *slot == Some(literal.positive) {
            return Ok(true);
        }
        *slot = Some(!literal.positive);
    }
    loop {
        let mut changed = false;
        for clause in formula.clauses.iter().chain(accepted) {
            work.charge(1)?;
            match inspect(clause, &assignment, work)? {
                ClauseState::False => return Ok(true),
                ClauseState::Unit(literal) => {
                    assignment[literal.variable] = Some(literal.positive);
                    changed = true;
                }
                ClauseState::Open => {}
            }
        }
        if !changed {
            return Ok(false);
        }
    }
}

enum ClauseState {
    False,
    Unit(Literal),
    Open,
}

fn inspect(
    clause: &[Literal],
    assignment: &[Option<bool>],
    work: &mut Work,
) -> Result<ClauseState, ProofError> {
    let mut unit = None;
    for &literal in clause {
        work.charge(1)?;
        match assignment[literal.variable] {
            Some(value) if value == literal.positive => return Ok(ClauseState::Open),
            Some(_) => {}
            None if unit.is_some_and(|previous| previous != literal) => {
                return Ok(ClauseState::Open);
            }
            None => unit = Some(literal),
        }
    }
    Ok(unit.map_or(ClauseState::False, ClauseState::Unit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boolean_clauses::ClauseLimits;

    const LIMITS: ProofLimits = ProofLimits {
        work: 1000,
        clauses: 8,
        literal_occurrences: 32,
        clause_width: 4,
    };

    fn formula(variables: usize, clauses: &[Vec<i32>]) -> BooleanFormula {
        BooleanFormula::new(
            variables,
            clauses,
            ClauseLimits {
                variables: 4,
                clauses: 8,
                literal_occurrences: 32,
                clause_width: 4,
            },
        )
        .unwrap()
    }

    #[test]
    fn checks_a_learned_unit_and_requires_the_final_contradiction() {
        let expression = formula(2, &[vec![1, 2], vec![1, -2], vec![-1, 2], vec![-1, -2]]);
        let proof = [vec![1], vec![]];
        let receipt = expression.check_rup(&proof, LIMITS).unwrap();
        assert_eq!(receipt.clauses, 2);
        for work in [receipt.work - 1, receipt.work, receipt.work + 1] {
            let answer = expression.check_rup(&proof, ProofLimits { work, ..LIMITS });
            if work < receipt.work {
                assert!(matches!(answer, Err(ProofError::Cutoff { .. })));
            } else {
                assert_eq!(answer.unwrap(), receipt);
            }
        }
        assert_eq!(
            expression.check_rup(&proof[..1], LIMITS),
            Err(ProofError::MissingFinalContradiction)
        );
        assert_eq!(
            expression.check_rup(&[vec![], vec![1], vec![]], LIMITS),
            Err(ProofError::MissingFinalContradiction)
        );
        assert_eq!(
            expression.check_rup(&[vec![]], LIMITS),
            Err(ProofError::InvalidDerivation { clause: 0 })
        );
    }

    #[test]
    fn rejects_strengthening_and_invalid_literals() {
        let expression = formula(2, &[vec![1, 2]]);
        assert_eq!(
            expression.check_rup(&[vec![1], vec![]], LIMITS),
            Err(ProofError::InvalidDerivation { clause: 0 })
        );
        for literal in [0, 3, i32::MIN] {
            assert_eq!(
                expression.check_rup(&[vec![literal], vec![]], LIMITS),
                Err(ProofError::InvalidLiteral { clause: 0, literal })
            );
        }
    }

    #[test]
    fn root_contradictions_include_empty_and_duplicate_unit_clauses() {
        for expression in [formula(0, &[vec![]]), formula(1, &[vec![1, 1], vec![-1]])] {
            assert!(expression.check_rup(&[vec![]], LIMITS).is_ok());
        }
        let tautology = formula(1, &[vec![1, -1]]);
        assert!(matches!(
            tautology.check_rup(&[vec![]], LIMITS),
            Err(ProofError::InvalidDerivation { .. })
        ));
    }
}
