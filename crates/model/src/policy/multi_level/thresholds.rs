// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Validated complete per-level deterioration thresholds.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize, Serializer};
use thiserror::Error;

use crate::{MultiLevelScore, ScoreArithmeticError, ScoreLevelId, ScoreSchema};

/// Invalid complete per-level threshold configuration.
#[derive(Clone, Debug, Eq, Error, PartialEq, Serialize, Deserialize)]
pub enum ThresholdConfigError {
    /// Serialized limit count differs from schema arity.
    #[error("threshold arity mismatch: expected {expected}, found {actual}")]
    ArityMismatch {
        /// Schema level count.
        expected: usize,
        /// Serialized limit count.
        actual: usize,
    },
    /// A schema level has no configured limit.
    #[error("missing threshold for score level {level_id:?}")]
    MissingLevel {
        /// Missing level.
        level_id: ScoreLevelId,
    },
    /// A configured limit names no schema level.
    #[error("extra threshold for score level {level_id:?}")]
    ExtraLevel {
        /// Extra level.
        level_id: ScoreLevelId,
    },
    /// Deterioration limits cannot be negative.
    #[error("negative threshold {limit} for score level {level_id:?}")]
    NegativeLimit {
        /// Invalid level.
        level_id: ScoreLevelId,
        /// Invalid negative limit.
        limit: i64,
    },
}

/// Validated complete per-level deterioration limits in schema order.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(try_from = "UncheckedThresholds")]
pub struct MultiLevelAcceptanceThresholds {
    schema: ScoreSchema,
    ordered_limits: Vec<i64>,
}

#[derive(Deserialize)]
struct UncheckedThresholds {
    schema: ScoreSchema,
    limits: BTreeMap<ScoreLevelId, i64>,
}

impl TryFrom<UncheckedThresholds> for MultiLevelAcceptanceThresholds {
    type Error = ThresholdConfigError;

    fn try_from(value: UncheckedThresholds) -> Result<Self, Self::Error> {
        Self::new(&value.schema, value.limits)
    }
}

impl MultiLevelAcceptanceThresholds {
    /// Validates exact level coverage and non-negative limits.
    pub fn new(
        schema: &ScoreSchema,
        limits: BTreeMap<ScoreLevelId, i64>,
    ) -> Result<Self, ThresholdConfigError> {
        for level_id in limits.keys() {
            if !schema.levels().contains(level_id) {
                return Err(ThresholdConfigError::ExtraLevel {
                    level_id: level_id.clone(),
                });
            }
        }
        for level_id in schema.levels() {
            let limit = limits.get(level_id).copied().ok_or_else(|| {
                ThresholdConfigError::MissingLevel {
                    level_id: level_id.clone(),
                }
            })?;
            if limit < 0 {
                return Err(ThresholdConfigError::NegativeLimit {
                    level_id: level_id.clone(),
                    limit,
                });
            }
        }
        let ordered_limits = schema
            .levels()
            .iter()
            .filter_map(|level_id| limits.get(level_id).copied())
            .collect();
        Ok(Self {
            schema: schema.clone(),
            ordered_limits,
        })
    }

    /// Returns the threshold schema.
    pub const fn schema(&self) -> &ScoreSchema {
        &self.schema
    }

    /// Returns nonnegative deterioration limits in exact score-schema order.
    ///
    /// This typed view lets configuration discovery preserve level identity and
    /// order without decoding this value's serialized representation.
    #[must_use]
    pub fn ordered_limits(&self) -> &[i64] {
        &self.ordered_limits
    }

    /// Returns limits in schema order.
    pub(super) fn accepts(&self, deterioration: &[i64]) -> bool {
        deterioration
            .iter()
            .zip(&self.ordered_limits)
            .all(|(value, limit)| value <= limit)
    }
}

impl Serialize for MultiLevelAcceptanceThresholds {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let limits = self
            .schema
            .levels()
            .iter()
            .cloned()
            .zip(self.ordered_limits.iter().copied())
            .collect::<BTreeMap<_, _>>();
        WireThresholds {
            schema: &self.schema,
            limits,
        }
        .serialize(serializer)
    }
}

#[derive(Serialize)]
struct WireThresholds<'schema> {
    schema: &'schema ScoreSchema,
    limits: BTreeMap<ScoreLevelId, i64>,
}

pub(super) fn checked_deterioration(
    candidate: &MultiLevelScore,
    current: &MultiLevelScore,
) -> Result<Vec<i64>, ScoreArithmeticError> {
    if candidate.schema() != current.schema() {
        return Err(ScoreArithmeticError::SchemaMismatch);
    }
    candidate
        .values()
        .iter()
        .zip(current.values())
        .zip(candidate.schema().levels())
        .map(|((&candidate_value, &current_value), level_id)| {
            let delta = (i128::from(candidate_value) - i128::from(current_value)).max(0);
            i64::try_from(delta).map_err(|_conversion_error| ScoreArithmeticError::DeltaOverflow {
                level_id: level_id.clone(),
            })
        })
        .collect()
}
