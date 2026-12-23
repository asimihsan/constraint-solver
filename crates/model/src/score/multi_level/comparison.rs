// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{MultiLevelScore, ScoreSchemaIdentity};

/// Failure to compare scores with incompatible schemas.
#[derive(Clone, Debug, Eq, Error, PartialEq, Serialize, Deserialize)]
pub enum ScoreComparisonError {
    /// Schema identity differs, so value positions do not share proven semantics.
    #[error("cannot compare score schemas {left:?} and {right:?}")]
    SchemaMismatch {
        /// Left operand identity.
        left: ScoreSchemaIdentity,
        /// Right operand identity.
        right: ScoreSchemaIdentity,
    },
}

pub(super) fn compare(
    left: &MultiLevelScore,
    right: &MultiLevelScore,
) -> Result<Ordering, ScoreComparisonError> {
    if left.schema() != right.schema() {
        return Err(ScoreComparisonError::SchemaMismatch {
            left: left.schema().identity().clone(),
            right: right.schema().identity().clone(),
        });
    }
    Ok(left.values().cmp(right.values()))
}
