// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::collections::{BTreeMap, BTreeSet};

use crate::sha256::hex_digest;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    EvaluatedScore, ScoreLevelId, ScoreSchema, ScoreValidationError,
    objective_attribution::ObjectiveOwnerIndex,
};

use super::{
    OBJECTIVE_OBSERVATION_SCHEMA_VERSION, ObjectiveComponentDefinition, ObjectiveComponentId,
    ObjectiveObservationContract, ObjectiveObservationContractDigest, ObjectiveObservationSnapshot,
    ObjectiveParticipation,
};

/// A contract whose schema, ordering, participation, ownership, and digest are proven valid.
#[derive(Clone, Debug)]
pub struct ValidatedObjectiveObservationContract {
    contract: ObjectiveObservationContract,
    digest: ObjectiveObservationContractDigest,
    definitions: BTreeMap<ObjectiveComponentId, ObjectiveComponentDefinition>,
    owner_index: ObjectiveOwnerIndex,
}

/// A complete canonical snapshot proven against one contract and authoritative score.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedObjectiveObservationSnapshot {
    snapshot: ObjectiveObservationSnapshot,
}

impl ValidatedObjectiveObservationSnapshot {
    /// Returns the validated role-neutral snapshot.
    pub const fn snapshot(&self) -> &ObjectiveObservationSnapshot {
        &self.snapshot
    }

    /// Returns the contract digest bound into this snapshot.
    pub const fn contract_digest(&self) -> &ObjectiveObservationContractDigest {
        &self.snapshot.contract_digest
    }
}

impl ValidatedObjectiveObservationContract {
    /// Returns the validated immutable contract.
    pub const fn contract(&self) -> &ObjectiveObservationContract {
        &self.contract
    }
    /// Returns its canonical SHA-256 digest.
    pub const fn digest(&self) -> &ObjectiveObservationContractDigest {
        &self.digest
    }
    /// Resolves a component definition by stable ID.
    pub fn component(&self, id: &ObjectiveComponentId) -> Option<&ObjectiveComponentDefinition> {
        self.definitions.get(id)
    }
    /// Returns the frozen component-ordinal-to-owners attribution index.
    pub(crate) const fn owner_index(&self) -> &ObjectiveOwnerIndex {
        &self.owner_index
    }
    /// Validates a complete snapshot and its exact authoritative evaluated score.
    pub fn validate_snapshot(
        &self,
        snapshot: &ObjectiveObservationSnapshot,
        evaluated_score: &EvaluatedScore,
    ) -> Result<ValidatedObjectiveObservationSnapshot, ObjectiveObservationValidationError> {
        validate_snapshot(self, snapshot, evaluated_score)
    }
    /// Validates a role binding and its complete ledger against an authoritative score.
    pub fn validate_binding(
        &self,
        binding: &super::ObjectiveObservationBinding,
        evaluated_score: &EvaluatedScore,
    ) -> Result<ValidatedObjectiveObservationSnapshot, ObjectiveObservationValidationError> {
        self.validate_snapshot(&binding.snapshot, evaluated_score)
    }
}

impl ObjectiveObservationContract {
    /// Validates this plain-data contract and computes its canonical digest.
    pub fn validate(
        self,
    ) -> Result<ValidatedObjectiveObservationContract, ObjectiveObservationValidationError> {
        validate_contract(self)
    }
}

/// Closed failures for catalog and complete-ledger validation.
#[derive(Clone, Debug, Eq, Error, PartialEq, Serialize, Deserialize)]
pub enum ObjectiveObservationValidationError {
    /// Contract or snapshot schema version is unsupported.
    #[error("unsupported objective observation schema version {actual}; expected {expected}")]
    UnsupportedSchemaVersion {
        /// Supported version.
        expected: u32,
        /// Supplied version.
        actual: u32,
    },
    /// Embedded score schema is malformed.
    #[error("invalid score schema: {source}")]
    InvalidScoreSchema {
        /// Typed score-schema validation failure.
        source: ScoreValidationError,
    },
    /// Canonical contract bytes could not be produced.
    #[error("objective contract canonical encoding failed")]
    CanonicalEncodingFailure,
    /// Component ID is empty.
    #[error("objective component ID must not be empty")]
    EmptyComponentId,
    /// Semantic reference is empty.
    #[error("objective semantic reference must not be empty for {component_id:?}")]
    EmptySemanticRef {
        /// Component with the empty reference.
        component_id: ObjectiveComponentId,
    },
    /// Numeric unit is empty.
    #[error("numeric unit must not be empty for {component_id:?}")]
    EmptyNumericUnit {
        /// Component with the empty unit.
        component_id: ObjectiveComponentId,
    },
    /// Contract has no components.
    #[error("objective component catalog must not be empty")]
    EmptyCatalog,
    /// Component ID occurs more than once.
    #[error("duplicate objective component {component_id:?}")]
    DuplicateComponent {
        /// Repeated component ID.
        component_id: ObjectiveComponentId,
    },
    /// Component catalog is not sorted by ID.
    #[error("objective components are not in canonical ID order at {component_id:?}")]
    NonCanonicalComponentOrder {
        /// First out-of-order component.
        component_id: ObjectiveComponentId,
    },
    /// Participating component names an absent score level.
    #[error("component {component_id:?} participates in unknown score level {level_id:?}")]
    UnknownParticipationLevel {
        /// Component naming the unknown level.
        component_id: ObjectiveComponentId,
        /// Level absent from the score schema.
        level_id: ScoreLevelId,
    },
    /// Score level has no participating component.
    #[error("score level {level_id:?} has no participating component")]
    MissingParticipatingLevel {
        /// Unrepresented score level.
        level_id: ScoreLevelId,
    },
    /// Ownership declaration names an absent component.
    #[error("ownership declaration names unknown component {component_id:?}")]
    UnknownOwnedComponent {
        /// Absent component ID.
        component_id: ObjectiveComponentId,
    },
    /// Ownership identity is empty.
    #[error("objective owner identity must not be empty")]
    EmptyOwnerKey,
    /// Same owner/component pair is declared twice.
    #[error("duplicate ownership declaration")]
    DuplicateOwnership,
    /// Ownership declarations are not in canonical tuple order.
    #[error("ownership declarations are not canonically ordered")]
    NonCanonicalOwnershipOrder,
    /// Snapshot digest differs from the validated contract.
    #[error("snapshot contract digest does not match")]
    ContractDigestMismatch,
    /// Snapshot does not contain exactly the catalog cardinality.
    #[error("snapshot has {actual} observations; expected {expected}")]
    IncompleteLedger {
        /// Catalog component count.
        expected: usize,
        /// Snapshot observation count.
        actual: usize,
    },
    /// Snapshot names an absent component.
    #[error("snapshot names unknown component {component_id:?}")]
    UnknownSnapshotComponent {
        /// Unknown component ID.
        component_id: ObjectiveComponentId,
    },
    /// Snapshot repeats a component.
    #[error("duplicate snapshot component {component_id:?}")]
    DuplicateSnapshotComponent {
        /// Repeated component ID.
        component_id: ObjectiveComponentId,
    },
    /// Snapshot components are not in canonical catalog order.
    #[error("snapshot components are not canonically ordered at {component_id:?}")]
    NonCanonicalSnapshotOrder {
        /// First out-of-order component.
        component_id: ObjectiveComponentId,
    },
    /// Subject kind or ID is empty.
    #[error("objective subject kind and ID must not be empty")]
    EmptySubjectRef,
    /// Subject occurs more than once within a component.
    #[error("duplicate objective subject reference")]
    DuplicateSubjectRef,
    /// Subjects are not in canonical tuple order.
    #[error("objective subject references are not canonically ordered")]
    NonCanonicalSubjectOrder,
    /// Participating component sum does not fit the score representation.
    #[error("objective aggregate overflowed score level {level_id:?}")]
    AggregateOverflow {
        /// Score level whose sum overflowed.
        level_id: ScoreLevelId,
    },
    /// Evaluated score uses a different schema identity.
    #[error("evaluated score schema does not match objective contract")]
    ScoreSchemaMismatch,
    /// Ledger totals differ from the authoritative evaluated score.
    #[error("objective ledger totals do not equal evaluated score")]
    ScoreMismatch,
}

#[expect(
    clippy::too_many_lines,
    reason = "validation precedence is clearest in one linear contract preflight"
)]
fn validate_contract(
    contract: ObjectiveObservationContract,
) -> Result<ValidatedObjectiveObservationContract, ObjectiveObservationValidationError> {
    if contract.schema_version != OBJECTIVE_OBSERVATION_SCHEMA_VERSION {
        return Err(
            ObjectiveObservationValidationError::UnsupportedSchemaVersion {
                expected: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
                actual: contract.schema_version,
            },
        );
    }
    ScoreSchema::new(
        contract.score_schema.name.clone(),
        contract.score_schema.version,
        contract.score_schema.levels.clone(),
    )
    .map_err(|source| ObjectiveObservationValidationError::InvalidScoreSchema { source })?;
    if contract.components.is_empty() {
        return Err(ObjectiveObservationValidationError::EmptyCatalog);
    }
    let levels = contract
        .score_schema
        .levels
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    let mut participating = BTreeSet::new();
    let mut definitions = BTreeMap::new();
    let mut previous = None;
    for definition in &contract.components {
        let id = &definition.identity.id;
        if id.as_str().is_empty() {
            return Err(ObjectiveObservationValidationError::EmptyComponentId);
        }
        if definition.identity.semantic_ref.as_str().is_empty() {
            return Err(ObjectiveObservationValidationError::EmptySemanticRef {
                component_id: id.clone(),
            });
        }
        if definition.identity.numeric_unit.as_str().is_empty() {
            return Err(ObjectiveObservationValidationError::EmptyNumericUnit {
                component_id: id.clone(),
            });
        }
        if previous.as_ref().is_some_and(|old| old >= id) {
            return Err(if old_eq(previous.as_ref(), id) {
                ObjectiveObservationValidationError::DuplicateComponent {
                    component_id: id.clone(),
                }
            } else {
                ObjectiveObservationValidationError::NonCanonicalComponentOrder {
                    component_id: id.clone(),
                }
            });
        }
        if let ObjectiveParticipation::ScoreLevel(level_id) = &definition.participation {
            if !levels.contains(level_id) {
                return Err(
                    ObjectiveObservationValidationError::UnknownParticipationLevel {
                        component_id: id.clone(),
                        level_id: level_id.clone(),
                    },
                );
            }
            participating.insert(level_id.clone());
        }
        definitions.insert(id.clone(), definition.clone());
        previous = Some(id.clone());
    }
    for level_id in &contract.score_schema.levels {
        if !participating.contains(level_id) {
            return Err(
                ObjectiveObservationValidationError::MissingParticipatingLevel {
                    level_id: level_id.clone(),
                },
            );
        }
    }
    let mut previous_owner = None;
    for declaration in &contract.ownership {
        if declaration.owner.is_empty() {
            return Err(ObjectiveObservationValidationError::EmptyOwnerKey);
        }
        if !definitions.contains_key(&declaration.component_id) {
            return Err(ObjectiveObservationValidationError::UnknownOwnedComponent {
                component_id: declaration.component_id.clone(),
            });
        }
        let key = (declaration.owner.clone(), declaration.component_id.clone());
        if previous_owner.as_ref().is_some_and(|old| old >= &key) {
            return Err(if previous_owner.as_ref() == Some(&key) {
                ObjectiveObservationValidationError::DuplicateOwnership
            } else {
                ObjectiveObservationValidationError::NonCanonicalOwnershipOrder
            });
        }
        previous_owner = Some(key);
    }
    let bytes = serde_json::to_vec(&contract)
        .map_err(|_error| ObjectiveObservationValidationError::CanonicalEncodingFailure)?;
    let digest = ObjectiveObservationContractDigest::from_sha256(hex_digest(bytes));
    let owner_index = ObjectiveOwnerIndex::new(&contract.components, &contract.ownership);
    Ok(ValidatedObjectiveObservationContract {
        contract,
        digest,
        definitions,
        owner_index,
    })
}

fn old_eq(previous: Option<&ObjectiveComponentId>, id: &ObjectiveComponentId) -> bool {
    previous == Some(id)
}

fn validate_snapshot(
    contract: &ValidatedObjectiveObservationContract,
    snapshot: &ObjectiveObservationSnapshot,
    score: &EvaluatedScore,
) -> Result<ValidatedObjectiveObservationSnapshot, ObjectiveObservationValidationError> {
    if snapshot.schema_version != OBJECTIVE_OBSERVATION_SCHEMA_VERSION {
        return Err(
            ObjectiveObservationValidationError::UnsupportedSchemaVersion {
                expected: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
                actual: snapshot.schema_version,
            },
        );
    }
    if &snapshot.contract_digest != contract.digest() {
        return Err(ObjectiveObservationValidationError::ContractDigestMismatch);
    }
    if score.score.schema().identity() != &contract.contract.score_schema {
        return Err(ObjectiveObservationValidationError::ScoreSchemaMismatch);
    }
    let mut totals = BTreeMap::<ScoreLevelId, i128>::new();
    let mut previous = None;
    for observation in &snapshot.observations {
        let Some(definition) = contract.definitions.get(&observation.component_id) else {
            return Err(
                ObjectiveObservationValidationError::UnknownSnapshotComponent {
                    component_id: observation.component_id.clone(),
                },
            );
        };
        if previous
            .as_ref()
            .is_some_and(|old| old >= &observation.component_id)
        {
            return Err(if previous.as_ref() == Some(&observation.component_id) {
                ObjectiveObservationValidationError::DuplicateSnapshotComponent {
                    component_id: observation.component_id.clone(),
                }
            } else {
                ObjectiveObservationValidationError::NonCanonicalSnapshotOrder {
                    component_id: observation.component_id.clone(),
                }
            });
        }
        let mut prior_subject = None;
        for subject in &observation.subjects {
            if subject.kind_id.as_str().is_empty() || subject.subject_id.as_str().is_empty() {
                return Err(ObjectiveObservationValidationError::EmptySubjectRef);
            }
            if prior_subject.as_ref().is_some_and(|old| old >= subject) {
                return Err(if prior_subject.as_ref() == Some(subject) {
                    ObjectiveObservationValidationError::DuplicateSubjectRef
                } else {
                    ObjectiveObservationValidationError::NonCanonicalSubjectOrder
                });
            }
            prior_subject = Some(subject.clone());
        }
        if let ObjectiveParticipation::ScoreLevel(level_id) = &definition.participation {
            *totals.entry(level_id.clone()).or_default() +=
                i128::from(observation.normalized_value);
        }
        previous = Some(observation.component_id.clone());
    }
    if snapshot.observations.len() != contract.definitions.len() {
        return Err(ObjectiveObservationValidationError::IncompleteLedger {
            expected: contract.definitions.len(),
            actual: snapshot.observations.len(),
        });
    }
    let mut narrowed = Vec::with_capacity(contract.contract.score_schema.levels.len());
    for level_id in &contract.contract.score_schema.levels {
        narrowed.push(i64::try_from(*totals.get(level_id).unwrap_or(&0)).map_err(
            |_conversion| ObjectiveObservationValidationError::AggregateOverflow {
                level_id: level_id.clone(),
            },
        )?);
    }
    if narrowed != score.score.values() {
        return Err(ObjectiveObservationValidationError::ScoreMismatch);
    }
    Ok(ValidatedObjectiveObservationSnapshot {
        snapshot: snapshot.clone(),
    })
}
