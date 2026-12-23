// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::{collections::BTreeSet, sync::Arc};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{MultiLevelScoreTerm, ScoreArithmeticError};

/// Stable ID for one semantic score level.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ScoreLevelId(String);

impl ScoreLevelId {
    /// Returns the string representation.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<T: Into<String>> From<T> for ScoreLevelId {
    fn from(value: T) -> Self {
        Self(value.into())
    }
}

/// Name and version identifying score semantics across serialization boundaries.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct ScoreSchemaIdentity {
    /// Stable schema name.
    pub name: String,
    /// Schema version, incremented when level semantics or ordering changes.
    pub version: u32,
    /// Ordered semantic levels bound to this identity.
    pub levels: Vec<ScoreLevelId>,
}

/// Ordered, unique score-level schema.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "UncheckedScoreSchema")]
pub struct ScoreSchema {
    identity: Arc<ScoreSchemaIdentity>,
}

#[derive(Deserialize)]
struct UncheckedScoreSchema {
    identity: ScoreSchemaIdentity,
}

impl TryFrom<UncheckedScoreSchema> for ScoreSchema {
    type Error = ScoreValidationError;
    fn try_from(value: UncheckedScoreSchema) -> Result<Self, Self::Error> {
        Self::new(
            value.identity.name,
            value.identity.version,
            value.identity.levels,
        )
    }
}

impl ScoreSchema {
    /// Creates and validates a named, versioned schema.
    pub fn new(
        name: impl Into<String>,
        version: u32,
        levels: impl IntoIterator<Item = impl Into<ScoreLevelId>>,
    ) -> Result<Self, ScoreValidationError> {
        let schema = Self {
            identity: Arc::new(ScoreSchemaIdentity {
                name: name.into(),
                version,
                levels: levels.into_iter().map(Into::into).collect(),
            }),
        };
        schema.validate()?;
        Ok(schema)
    }

    /// Returns schema identity.
    pub fn identity(&self) -> &ScoreSchemaIdentity {
        self.identity.as_ref()
    }

    /// Returns levels in lexicographic priority order.
    pub fn levels(&self) -> &[ScoreLevelId] {
        &self.identity.levels
    }

    pub(super) fn validate(&self) -> Result<(), ScoreValidationError> {
        if self.identity.name.is_empty() {
            return Err(ScoreValidationError::EmptySchemaName);
        }
        if self.identity.levels.is_empty() {
            return Err(ScoreValidationError::EmptySchema);
        }
        let mut seen = BTreeSet::new();
        for level in &self.identity.levels {
            if level.as_str().is_empty() {
                return Err(ScoreValidationError::EmptyLevelId);
            }
            if !seen.insert(level) {
                return Err(ScoreValidationError::DuplicateLevel {
                    level_id: level.clone(),
                });
            }
        }
        Ok(())
    }

    pub(super) fn validate_arity(&self, actual: usize) -> Result<(), ScoreValidationError> {
        if actual == self.identity.levels.len() {
            Ok(())
        } else {
            Err(ScoreValidationError::ArityMismatch {
                expected: self.identity.levels.len(),
                actual,
            })
        }
    }

    pub(super) fn validate_terms(
        &self,
        terms: &[MultiLevelScoreTerm],
    ) -> Result<(), ScoreValidationError> {
        let mut previous_index = None;
        for term in terms {
            let Some(index) = self
                .identity
                .levels
                .iter()
                .position(|level| level == &term.level_id)
            else {
                return Err(ScoreValidationError::UnknownTermLevel {
                    level_id: term.level_id.clone(),
                });
            };
            if previous_index.is_some_and(|previous| index < previous) {
                return Err(ScoreValidationError::NonCanonicalTermOrder {
                    level_id: term.level_id.clone(),
                });
            }
            previous_index = Some(index);
        }
        Ok(())
    }
}

/// Invalid score schema, values, or diagnostic terms.
#[derive(Clone, Debug, Eq, Error, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum ScoreValidationError {
    /// Schema has no levels.
    #[error("score schema must contain at least one level")]
    EmptySchema,
    /// Schema name is empty.
    #[error("score schema name must not be empty")]
    EmptySchemaName,
    /// Level ID is empty.
    #[error("score level ID must not be empty")]
    EmptyLevelId,
    /// Level IDs must be unique.
    #[error("duplicate score level {level_id:?}")]
    DuplicateLevel {
        /// Repeated level ID.
        level_id: ScoreLevelId,
    },
    /// Values must exactly match schema arity.
    #[error("score arity mismatch: expected {expected}, found {actual}")]
    ArityMismatch {
        /// Schema level count.
        expected: usize,
        /// Supplied value count.
        actual: usize,
    },
    /// Term names a level absent from the schema.
    #[error("score term names unknown level {level_id:?}")]
    UnknownTermLevel {
        /// Unknown level ID.
        level_id: ScoreLevelId,
    },
    /// Terms must be grouped in schema order.
    #[error("score term for {level_id:?} is not in canonical schema order")]
    NonCanonicalTermOrder {
        /// First out-of-order level ID.
        level_id: ScoreLevelId,
    },
    /// Serialized totals conflict with authoritative term-derived totals.
    #[error("serialized score values conflict with term-derived values")]
    ConflictingTermValues,
    /// Checked score arithmetic failed.
    #[error(transparent)]
    Arithmetic(#[from] ScoreArithmeticError),
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::ScoreSchema;

    #[test]
    fn cloning_a_schema_shares_its_validated_identity() {
        let schema =
            ScoreSchema::new("fixture", 1, ["hard", "soft"]).expect("fixture schema is valid");
        let cloned = schema.clone();

        assert!(Arc::ptr_eq(&schema.identity, &cloned.identity));
    }
}
