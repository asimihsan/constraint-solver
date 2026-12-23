// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{MultiLevelScore, MultiLevelScoreTerm, ScoreLevelId, ScoreSchema};

/// Checked multi-level score arithmetic failure.
#[derive(Clone, Debug, Eq, Error, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum ScoreArithmeticError {
    /// A weighted term cannot be represented as `i64`.
    #[error("term multiplication overflow for {key} at level {level_id:?}")]
    TermMultiplicationOverflow {
        /// Feature whose multiplication overflowed.
        key: String,
        /// Level receiving the term.
        level_id: ScoreLevelId,
    },
    /// Aggregated level value cannot be represented as `i64`.
    #[error("aggregation overflow at level {level_id:?}")]
    AggregationOverflow {
        /// Level whose aggregate overflowed.
        level_id: ScoreLevelId,
    },
    /// Delta cannot be represented as `i64`.
    #[error("delta overflow at level {level_id:?}")]
    DeltaOverflow {
        /// Level whose delta overflowed.
        level_id: ScoreLevelId,
    },
    /// Threshold sum cannot be represented as `i64`.
    #[error("threshold addition overflow at level {level_id:?}")]
    ThresholdAdditionOverflow {
        /// Level whose threshold sum overflowed.
        level_id: ScoreLevelId,
    },
    /// Arithmetic operands use different schemas.
    #[error("score arithmetic requires equal schema identities")]
    SchemaMismatch,
    /// Threshold count differs from schema arity.
    #[error("threshold arity mismatch: expected {expected}, found {actual}")]
    ThresholdArityMismatch {
        /// Schema level count.
        expected: usize,
        /// Supplied threshold count.
        actual: usize,
    },
}

pub(super) fn aggregate_terms(
    schema: &ScoreSchema,
    terms: &[MultiLevelScoreTerm],
) -> Result<Vec<i64>, ScoreArithmeticError> {
    let mut totals = vec![0_i128; schema.levels().len()];
    for term in terms {
        let Some(index) = schema
            .levels()
            .iter()
            .position(|level| level == &term.level_id)
        else {
            return Err(ScoreArithmeticError::SchemaMismatch);
        };
        let contribution = i128::from(term.weight) * i128::from(term.value);
        i64::try_from(contribution).map_err(|_conversion_error| {
            ScoreArithmeticError::TermMultiplicationOverflow {
                key: term.key.as_str().to_owned(),
                level_id: term.level_id.clone(),
            }
        })?;
        totals[index] = totals[index].checked_add(contribution).ok_or_else(|| {
            ScoreArithmeticError::AggregationOverflow {
                level_id: term.level_id.clone(),
            }
        })?;
    }
    totals
        .into_iter()
        .zip(schema.levels())
        .map(|(total, level_id)| {
            i64::try_from(total).map_err(|_conversion_error| {
                ScoreArithmeticError::AggregationOverflow {
                    level_id: level_id.clone(),
                }
            })
        })
        .collect()
}

pub(super) fn checked_delta(
    score: &MultiLevelScore,
    reference: &MultiLevelScore,
) -> Result<Vec<i64>, ScoreArithmeticError> {
    if score.schema() != reference.schema() {
        return Err(ScoreArithmeticError::SchemaMismatch);
    }
    score
        .values()
        .iter()
        .zip(reference.values())
        .zip(score.schema().levels())
        .map(|((&value, &reference_value), level_id)| {
            i64::try_from(i128::from(value) - i128::from(reference_value)).map_err(
                |_conversion_error| ScoreArithmeticError::DeltaOverflow {
                    level_id: level_id.clone(),
                },
            )
        })
        .collect()
}

pub(super) fn checked_add_thresholds(
    score: &MultiLevelScore,
    thresholds: impl IntoIterator<Item = i64>,
) -> Result<Vec<i64>, ScoreArithmeticError> {
    let threshold_values = thresholds.into_iter().collect::<Vec<_>>();
    if threshold_values.len() != score.values().len() {
        return Err(ScoreArithmeticError::ThresholdArityMismatch {
            expected: score.values().len(),
            actual: threshold_values.len(),
        });
    }
    score
        .values()
        .iter()
        .zip(threshold_values)
        .zip(score.schema().levels())
        .map(|((&value, threshold), level_id)| {
            i64::try_from(i128::from(value) + i128::from(threshold)).map_err(|_conversion_error| {
                ScoreArithmeticError::ThresholdAdditionOverflow {
                    level_id: level_id.clone(),
                }
            })
        })
        .collect()
}
