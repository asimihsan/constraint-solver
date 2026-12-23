// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

use crate::{NumericUnit, ScoreLevelId, ScoreSchemaIdentity};

macro_rules! objective_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// Creates an ID. Validation rejects an empty value at the contract boundary.
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }
            /// Returns the stable string value.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self::new(value)
            }
        }
    };
}

objective_id!(
    ObjectiveComponentId,
    "Stable identity of one normalized objective component."
);
objective_id!(
    ObjectiveSemanticRef,
    "Stable reference naming a component's semantic definition."
);
objective_id!(
    ObjectiveSubjectKindId,
    "Domain-owned kind of objective subject."
);
objective_id!(
    ObjectiveSubjectId,
    "Domain-owned stable objective subject ID."
);

/// Version of a component's normalization and semantic definition.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ObjectiveSemanticVersion(pub u32);

/// Stable component definition; participation deliberately is not identity.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ObjectiveComponentIdentity {
    /// Stable component ID.
    pub id: ObjectiveComponentId,
    /// Version of the referenced semantics and normalization.
    pub semantic_version: ObjectiveSemanticVersion,
    /// Stable reference to the semantic definition.
    pub semantic_ref: ObjectiveSemanticRef,
    /// Unit of the normalized integer value.
    pub numeric_unit: NumericUnit,
}

/// Whether and where a normalized component participates in authoritative score totals.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectiveParticipation {
    /// Component is retained as evidence but excluded from authoritative score totals.
    DiagnosticOnly,
    /// Component contributes to the named authoritative score level.
    ScoreLevel(ScoreLevelId),
}

/// One catalog component and its immutable participation policy.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ObjectiveComponentDefinition {
    /// Stable identity of the component.
    pub identity: ObjectiveComponentIdentity,
    /// Fixed score or diagnostic participation for this contract.
    pub participation: ObjectiveParticipation,
}

/// Domain-neutral reference to an entity represented by a component value.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct ObjectiveSubjectRef {
    /// Domain-owned subject-kind ID.
    pub kind_id: ObjectiveSubjectKindId,
    /// Stable subject ID within the kind.
    pub subject_id: ObjectiveSubjectId,
}

/// Immutable objective catalog and ownership declarations for one run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ObjectiveObservationContract {
    /// Objective contract wire-schema version.
    pub schema_version: u32,
    /// Exact authoritative score schema.
    pub score_schema: ScoreSchemaIdentity,
    /// Canonically ordered complete component catalog.
    pub components: Vec<ObjectiveComponentDefinition>,
    /// Canonically ordered component ownership declarations.
    pub ownership: Vec<crate::ObjectiveOwnershipDeclaration>,
}

/// Digest binding snapshots to one exact validated contract.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ObjectiveObservationContractDigest(String);

impl ObjectiveObservationContractDigest {
    /// Returns the lowercase SHA-256 hex digest.
    pub fn as_str(&self) -> &str {
        &self.0
    }
    pub(crate) const fn from_sha256(value: String) -> Self {
        Self(value)
    }
}

/// Aggregate normalized value and the exact subjects contributing to it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ObjectiveObservation {
    /// Catalog component being observed.
    pub component_id: ObjectiveComponentId,
    /// Exact normalized integer used by score arithmetic.
    pub normalized_value: i64,
    /// Canonical complete set of subjects contributing to the aggregate.
    pub subjects: Vec<ObjectiveSubjectRef>,
}

/// Role-neutral, versioned complete component ledger.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ObjectiveObservationSnapshot {
    /// Snapshot wire-schema version.
    pub schema_version: u32,
    /// Digest of the exact validated contract.
    pub contract_digest: ObjectiveObservationContractDigest,
    /// Complete observations in canonical catalog order.
    pub observations: Vec<ObjectiveObservation>,
}

/// Runtime role assigned without changing immutable snapshot bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectiveObservationRole {
    /// Snapshot captured before the run mutates state.
    RunStart,
    /// Snapshot representing the live accepted state.
    Current,
    /// Snapshot representing one evaluated proposal.
    Candidate,
    /// Snapshot representing the best state observed so far.
    BestSoFar,
}

/// A role-specific binding of a role-neutral snapshot.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ObjectiveObservationBinding {
    /// Runtime meaning assigned to the immutable snapshot.
    pub role: ObjectiveObservationRole,
    /// Role-neutral complete objective ledger.
    pub snapshot: ObjectiveObservationSnapshot,
}

/// Current wire version for objective contracts and snapshots.
pub const OBJECTIVE_OBSERVATION_SCHEMA_VERSION: u32 = 1;
