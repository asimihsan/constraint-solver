// SPDX-License-Identifier: MPL-2.0

use super::{
    BooleanFormula, BooleanVerdict, LearningAnswer, LearningLimits, LearningMode, Literal,
};
use crate::boolean_clauses::ProofError;

/// Memory limits for the optional addition-only proof transcript.
#[derive(Clone, Copy, Debug)]
pub struct ProofRecordingLimits {
    /// Maximum additions, including the concluding empty clause.
    pub clauses: usize,
    pub literal_occurrences: usize,
    pub clause_width: usize,
}

#[derive(Debug)]
pub struct LearningProof {
    pub answer: LearningAnswer,
    /// An unchecked proof is available only for a completed UNSAT search.
    /// Proof storage exhaustion is separate from the solver's work and verdict.
    pub proof: Result<Option<Vec<Vec<i32>>>, ProofError>,
}

impl BooleanFormula {
    /// Record installed clauses in search order, reserving space for the final
    /// contradiction. Call `check_rup` before relying on the resulting proof.
    pub fn solve_learning_with_proof(
        &self,
        limits: LearningLimits,
        mode: LearningMode,
        proof_limits: ProofRecordingLimits,
    ) -> Result<LearningProof, &'static str> {
        let mut clauses = Ok(Vec::new());
        let mut remaining = proof_limits.literal_occurrences;
        let answer = self.solve_learning_inner(limits, mode, &mut |addition| {
            let Ok(buffer) = &mut clauses else {
                return;
            };
            if buffer.len().saturating_add(1) >= proof_limits.clauses {
                clauses = Err(ProofError::Limit("clause count"));
            } else if addition.len() > proof_limits.clause_width {
                clauses = Err(ProofError::Limit("clause width"));
            } else if let Some(next) = remaining.checked_sub(addition.len()) {
                remaining = next;
                buffer.push(addition.iter().map(signed).collect());
            } else {
                clauses = Err(ProofError::Limit("literal count"));
            }
        })?;
        let proof = match answer.verdict {
            BooleanVerdict::Unsat if proof_limits.clauses == 0 => {
                Err(ProofError::Limit("clause count"))
            }
            BooleanVerdict::Unsat => clauses.map(|mut clauses| {
                clauses.push(Vec::new());
                Some(clauses)
            }),
            _ => Ok(None),
        };
        Ok(LearningProof { answer, proof })
    }
}

fn signed(literal: &Literal) -> i32 {
    let variable = (literal.variable + 1) as i32;
    if literal.positive {
        variable
    } else {
        -variable
    }
}
