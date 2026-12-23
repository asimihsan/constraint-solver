// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Versioned schema-aware score observations.

use crate::{
    EvaluatedScore, EvaluationStatus, MultiLevelScore, ScoreSchema, ScoreSchemaIdentity,
    ScoreValidationError,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Version of the score observation envelope.
pub const SCORE_OBSERVATION_SCHEMA_VERSION: u32 = 1;

/// Evaluation status carried by an observed score.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservedEvaluationStatus {
    /// The domain evaluator confirmed model feasibility.
    ModelFeasible,
    /// The domain evaluator confirmed model infeasibility.
    ModelInfeasible,
    /// Values were reported without a model-feasibility evaluation.
    NotEvaluated,
}

/// Schema-aware score envelope used by observability artifacts.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "UncheckedScoreObservation")]
pub struct ScoreObservation {
    /// Version of this envelope.
    pub schema_version: u32,
    /// Stable score-schema identity and ordered level IDs.
    pub schema: ScoreSchemaIdentity,
    /// Complete values in schema order.
    pub values: Vec<i64>,
    /// Independent model-evaluation status.
    pub status: ObservedEvaluationStatus,
}

#[derive(Deserialize)]
struct UncheckedScoreObservation {
    schema_version: u32,
    schema: ScoreSchemaIdentity,
    values: Vec<i64>,
    status: ObservedEvaluationStatus,
}

/// Invalid serialized score-observation evidence.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum ScoreObservationValidationError {
    /// The envelope version is not implemented by this build.
    #[error("unsupported score-observation schema version {actual}; expected {expected}")]
    UnsupportedVersion {
        /// Version implemented by this build.
        expected: u32,
        /// Version supplied by the serialized envelope.
        actual: u32,
    },
    /// The score schema identity or value vector is invalid.
    #[error(transparent)]
    InvalidScore(#[from] ScoreValidationError),
}

impl TryFrom<UncheckedScoreObservation> for ScoreObservation {
    type Error = ScoreObservationValidationError;

    fn try_from(value: UncheckedScoreObservation) -> Result<Self, Self::Error> {
        if value.schema_version != SCORE_OBSERVATION_SCHEMA_VERSION {
            return Err(ScoreObservationValidationError::UnsupportedVersion {
                expected: SCORE_OBSERVATION_SCHEMA_VERSION,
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
            status: value.status,
        })
    }
}

impl From<&EvaluatedScore> for ScoreObservation {
    fn from(score: &EvaluatedScore) -> Self {
        Self {
            schema_version: SCORE_OBSERVATION_SCHEMA_VERSION,
            schema: score.score.schema().identity().clone(),
            values: score.score.values().to_vec(),
            status: match score.status {
                EvaluationStatus::ModelFeasible => ObservedEvaluationStatus::ModelFeasible,
                EvaluationStatus::ModelInfeasible => ObservedEvaluationStatus::ModelInfeasible,
            },
        }
    }
}

impl ScoreObservation {
    /// Wraps schema-bound values without claiming feasibility.
    pub fn from_unevaluated(score: &MultiLevelScore) -> Self {
        Self {
            schema_version: SCORE_OBSERVATION_SCHEMA_VERSION,
            schema: score.schema().identity().clone(),
            values: score.values().to_vec(),
            status: ObservedEvaluationStatus::NotEvaluated,
        }
    }
}
