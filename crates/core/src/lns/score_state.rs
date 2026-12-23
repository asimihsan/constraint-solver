// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Validated authoritative score roles owned by LNS.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{EvaluatedScore, EvaluationStatus, ScoreSchemaIdentity};

/// Semantic role of an authoritative score at an LNS boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LnsScoreRole {
    /// Score supplied when the run starts.
    Initial,
    /// Optional score at which the run may terminate early.
    Target,
    /// Score of the currently installed accepted state.
    Current,
    /// Best score observed by the run.
    Best,
    /// Score retained with a complete archived state.
    ArchiveEntry,
    /// Score observed after restoring a complete state.
    Restored,
    /// Reversible pre-LNS candidate evaluation.
    PreLnsTrial,
    /// Selected pre-LNS seed installation.
    PreLnsSelected,
}

/// Invalid authoritative score supplied at an LNS state boundary.
#[derive(Clone, Debug, Eq, Error, PartialEq, Serialize, Deserialize)]
pub enum LnsScoreStateError {
    /// The state does not satisfy the model feasibility contract.
    #[error("{role:?} LNS state has status {actual:?}; expected model-feasible")]
    InvalidStatus {
        /// Invalid score role.
        role: LnsScoreRole,
        /// Observed evaluation status.
        actual: EvaluationStatus,
    },
    /// The state uses a score schema other than the run schema.
    #[error("{role:?} LNS state score schema does not match the run schema")]
    SchemaMismatch {
        /// Mismatched score role.
        role: LnsScoreRole,
        /// Score schema established by the initial state.
        expected: ScoreSchemaIdentity,
        /// Score schema supplied for the role.
        actual: ScoreSchemaIdentity,
    },
}

/// Validates a model-feasible authoritative score role.
pub(super) fn validate_lns_score(
    score: &EvaluatedScore,
    role: LnsScoreRole,
    expected_schema: Option<&ScoreSchemaIdentity>,
) -> Result<(), LnsScoreStateError> {
    if score.status != EvaluationStatus::ModelFeasible {
        return Err(LnsScoreStateError::InvalidStatus {
            role,
            actual: score.status,
        });
    }
    if let Some(expected) = expected_schema
        && score.score.schema().identity() != expected
    {
        return Err(LnsScoreStateError::SchemaMismatch {
            role,
            expected: expected.clone(),
            actual: score.score.schema().identity().clone(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{EvaluationStatus, MultiLevelScore, ScoreSchema};

    use super::{LnsScoreRole, LnsScoreStateError, validate_lns_score};

    fn score(name: &str, values: &[i64], status: EvaluationStatus) -> crate::EvaluatedScore {
        MultiLevelScore::from_values(
            ScoreSchema::new(name, 1, ["required", "quality", "cost"]).unwrap(),
            values.iter().copied(),
        )
        .unwrap()
        .evaluated(status)
    }

    #[test]
    fn rejects_infeasible_authoritative_role() {
        let invalid = score("lns", &[0, 2, 4], EvaluationStatus::ModelInfeasible);
        for role in [
            LnsScoreRole::Current,
            LnsScoreRole::Best,
            LnsScoreRole::ArchiveEntry,
            LnsScoreRole::Restored,
        ] {
            assert_eq!(
                validate_lns_score(&invalid, role, None),
                Err(LnsScoreStateError::InvalidStatus {
                    role,
                    actual: EvaluationStatus::ModelInfeasible,
                })
            );
        }
    }

    #[test]
    fn rejects_schema_mismatch_for_named_role() {
        let initial = score("lns", &[0, 2, 4], EvaluationStatus::ModelFeasible);
        let archived = score("other", &[0, 1, 3], EvaluationStatus::ModelFeasible);
        for role in [
            LnsScoreRole::Current,
            LnsScoreRole::Best,
            LnsScoreRole::ArchiveEntry,
            LnsScoreRole::Restored,
        ] {
            assert!(matches!(
                validate_lns_score(
                    &archived,
                    role,
                    Some(initial.score.schema().identity()),
                ),
                Err(LnsScoreStateError::SchemaMismatch {
                    role: error_role,
                    ..
                }) if error_role == role
            ));
        }
    }
}
