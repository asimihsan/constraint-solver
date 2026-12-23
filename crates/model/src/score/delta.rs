// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Versioned score-delta evidence.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    EvaluatedScore, MultiLevelScore, ScoreArithmeticError, ScoreSchema, ScoreSchemaIdentity,
    ScoreValidationError,
};

/// Serialization version for checked per-level score deltas.
pub const SCORE_DELTA_SCHEMA_VERSION: u32 = 2;

/// Difference between two score vectors. Negative values are improvements.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "UncheckedScoreDelta")]
pub struct ScoreDelta {
    /// Version of this serialized score-delta schema.
    pub schema_version: u32,
    /// Schema identity naming every delta position.
    pub schema: ScoreSchemaIdentity,
    /// `after - before` in schema order; negative at the first nonzero level is improvement.
    pub values: Vec<i64>,
}

#[derive(Deserialize)]
struct UncheckedScoreDelta {
    schema_version: u32,
    schema: ScoreSchemaIdentity,
    values: Vec<i64>,
}

/// Invalid serialized per-level score-delta evidence.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum ScoreDeltaValidationError {
    /// The envelope version is not implemented by this build.
    #[error("unsupported score-delta schema version {actual}; expected {expected}")]
    UnsupportedVersion {
        /// Version implemented by this build.
        expected: u32,
        /// Version supplied by the serialized envelope.
        actual: u32,
    },
    /// The score schema identity or delta vector is invalid.
    #[error(transparent)]
    InvalidScore(#[from] ScoreValidationError),
}

impl TryFrom<UncheckedScoreDelta> for ScoreDelta {
    type Error = ScoreDeltaValidationError;

    fn try_from(value: UncheckedScoreDelta) -> Result<Self, Self::Error> {
        if value.schema_version != SCORE_DELTA_SCHEMA_VERSION {
            return Err(ScoreDeltaValidationError::UnsupportedVersion {
                expected: SCORE_DELTA_SCHEMA_VERSION,
                actual: value.schema_version,
            });
        }
        let schema = ScoreSchema::new(
            value.schema.name.clone(),
            value.schema.version,
            value.schema.levels.clone(),
        )?;
        MultiLevelScore::from_values(schema, value.values.clone())?;
        Ok(Self {
            schema_version: value.schema_version,
            schema: value.schema,
            values: value.values,
        })
    }
}

impl ScoreDelta {
    /// Computes the score delta from `before` to `after`.
    pub fn between(
        before: &EvaluatedScore,
        after: &EvaluatedScore,
    ) -> Result<Self, ScoreArithmeticError> {
        let values = after.score.checked_delta_from(&before.score)?;
        Ok(Self {
            schema_version: SCORE_DELTA_SCHEMA_VERSION,
            schema: before.score.schema().identity().clone(),
            values,
        })
    }

    /// Returns true when the delta improves the schema-ordered lexicographic score.
    #[must_use]
    pub fn is_improvement(&self) -> bool {
        self.values
            .iter()
            .find(|value| **value != 0)
            .is_some_and(|value| *value < 0)
    }

    /// Returns true when the delta worsens the schema-ordered lexicographic score.
    #[must_use]
    pub fn is_regression(&self) -> bool {
        self.values
            .iter()
            .find(|value| **value != 0)
            .is_some_and(|value| *value > 0)
    }
}
