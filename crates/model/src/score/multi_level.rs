// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Validated backend-neutral multi-level scores.

mod arithmetic;
mod comparison;
mod schema;

pub use arithmetic::ScoreArithmeticError;
pub use comparison::ScoreComparisonError;
pub use schema::{ScoreLevelId, ScoreSchema, ScoreSchemaIdentity, ScoreValidationError};

use std::{cmp::Ordering, sync::Arc};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::FeatureKey;

/// A diagnostic contribution assigned to one score-schema level.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MultiLevelScoreTerm {
    /// Stable feature key for the contribution.
    pub key: FeatureKey,
    /// Schema level receiving the contribution.
    pub level_id: ScoreLevelId,
    /// Weight applied to the raw value.
    pub weight: i64,
    /// Raw value before weighting.
    pub value: i64,
    /// Human-readable diagnostic text.
    pub description: String,
}

impl MultiLevelScoreTerm {
    /// Creates a diagnostic term. Arithmetic is checked when constructing a score.
    pub fn new(
        key: impl Into<FeatureKey>,
        level_id: impl Into<ScoreLevelId>,
        weight: i64,
        value: i64,
        description: impl Into<String>,
    ) -> Self {
        Self {
            key: key.into(),
            level_id: level_id.into(),
            weight,
            value,
            description: description.into(),
        }
    }
}

/// A validated lexicographic score whose lower ordered value vector is better.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(try_from = "UncheckedMultiLevelScore")]
pub struct MultiLevelScore {
    schema: ScoreSchema,
    values: Arc<[i64]>,
    terms: Arc<[MultiLevelScoreTerm]>,
}

impl PartialEq for MultiLevelScore {
    fn eq(&self, other: &Self) -> bool {
        self.schema == other.schema && self.values == other.values
    }
}

impl Eq for MultiLevelScore {}

#[derive(Deserialize)]
struct UncheckedMultiLevelScore {
    schema: ScoreSchema,
    values: Vec<i64>,
    #[serde(default)]
    terms: Vec<MultiLevelScoreTerm>,
}

impl TryFrom<UncheckedMultiLevelScore> for MultiLevelScore {
    type Error = ScoreValidationError;

    fn try_from(value: UncheckedMultiLevelScore) -> Result<Self, Self::Error> {
        if value.terms.is_empty() {
            Self::from_values(value.schema, value.values)
        } else {
            let derived = Self::from_terms(value.schema, value.terms)?;
            if derived.values.as_ref() == value.values.as_slice() {
                Ok(derived)
            } else {
                Err(ScoreValidationError::ConflictingTermValues)
            }
        }
    }
}

impl MultiLevelScore {
    /// Constructs a score from authoritative direct values.
    pub fn from_values(
        schema: ScoreSchema,
        values: impl IntoIterator<Item = i64>,
    ) -> Result<Self, ScoreValidationError> {
        let value_vector = values.into_iter().collect::<Vec<_>>();
        schema.validate_arity(value_vector.len())?;
        Ok(Self {
            schema,
            values: value_vector.into(),
            terms: Arc::from([]),
        })
    }

    /// Constructs a score whose authoritative values are derived from checked terms.
    pub fn from_terms(
        schema: ScoreSchema,
        terms: Vec<MultiLevelScoreTerm>,
    ) -> Result<Self, ScoreValidationError> {
        schema.validate_terms(&terms)?;
        let values = arithmetic::aggregate_terms(&schema, &terms)?;
        Ok(Self {
            schema,
            values: values.into(),
            terms: terms.into(),
        })
    }

    /// Returns the schema.
    pub const fn schema(&self) -> &ScoreSchema {
        &self.schema
    }

    /// Returns canonical values in schema order.
    pub fn values(&self) -> &[i64] {
        &self.values
    }

    /// Returns diagnostic terms in canonical level order.
    pub fn terms(&self) -> &[MultiLevelScoreTerm] {
        &self.terms
    }

    /// Compares authoritative values and rejects different schema identities.
    pub fn compare(&self, other: &Self) -> Result<Ordering, ScoreComparisonError> {
        comparison::compare(self, other)
    }

    /// Alias emphasizing that diagnostic terms do not participate in ordering.
    pub fn cmp_values(&self, other: &Self) -> Result<Ordering, ScoreComparisonError> {
        self.compare(other)
    }

    /// Computes `self - reference` per level with checked conversion to `i64`.
    pub fn checked_delta_from(&self, reference: &Self) -> Result<Vec<i64>, ScoreArithmeticError> {
        arithmetic::checked_delta(self, reference)
    }

    /// Adds one threshold per level with checked conversion to `i64`.
    pub fn checked_add_thresholds(
        &self,
        thresholds: impl IntoIterator<Item = i64>,
    ) -> Result<Vec<i64>, ScoreArithmeticError> {
        arithmetic::checked_add_thresholds(self, thresholds)
    }

    /// Pairs this score with an explicit model-evaluation status.
    pub const fn evaluated(self, status: EvaluationStatus) -> EvaluatedScore {
        EvaluatedScore {
            score: self,
            status,
        }
    }
}

/// Whether the evaluated state satisfies the model's feasibility contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvaluationStatus {
    /// The state satisfies model feasibility.
    ModelFeasible,
    /// The state violates model feasibility.
    ModelInfeasible,
}

/// A score paired with model feasibility, serialized as adjacent fields.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EvaluatedScore {
    /// Authoritative score.
    pub score: MultiLevelScore,
    /// Model feasibility, intentionally separate from score levels.
    pub status: EvaluationStatus,
}

impl EvaluatedScore {
    /// Compares scores without considering evaluation status.
    pub fn compare_score(&self, other: &Self) -> Result<Ordering, ScoreComparisonError> {
        self.score.compare(&other.score)
    }

    /// Validates an expected status for a caller-owned semantic role.
    pub fn require_status(&self, expected: EvaluationStatus) -> Result<(), EvaluationStatusError> {
        if self.status == expected {
            Ok(())
        } else {
            Err(EvaluationStatusError {
                expected,
                actual: self.status,
            })
        }
    }
}

/// Failure from validating model-evaluation status.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq, Serialize, Deserialize)]
#[error("expected evaluation status {expected:?}, found {actual:?}")]
pub struct EvaluationStatusError {
    /// Required status.
    pub expected: EvaluationStatus,
    /// Actual status.
    pub actual: EvaluationStatus,
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{MultiLevelScore, ScoreSchema};

    #[test]
    fn cloning_a_score_shares_immutable_payloads() {
        let schema = ScoreSchema::new("fixture", 1, ["quality"]).expect("fixture schema is valid");
        let score = MultiLevelScore::from_values(schema, [7]).expect("fixture arity is valid");
        let cloned = score.clone();

        assert!(Arc::ptr_eq(&score.values, &cloned.values));
        assert!(Arc::ptr_eq(&score.terms, &cloned.terms));
    }
}
