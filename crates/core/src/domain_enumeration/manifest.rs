// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Versioned operator-domain manifests and closed classifications.

use std::collections::BTreeSet;

use blake3::Hasher;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::LnsOperatorId;

mod validation;
use validation::{validate_dimension, validate_operator_ids};

/// Current wire schema for [`ExhaustivenessManifest`].
pub const EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION: u16 = 1;

/// Stable digest of a validated manifest identity.
#[derive(Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct CanonicalIdentityDigest(pub [u8; 32]);

/// The closed vocabulary used to classify one domain dimension.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum DomainClassification {
    /// A finite canonical value source with an exact cardinality.
    FiniteEnumerated(FiniteEnumeratedDimension),
    /// A finite factored model solved by a declared proof system.
    FiniteSymbolic(FiniteSymbolicDimension),
    /// A deterministic subset of an unbounded domain.
    Unbounded {
        /// Why the dimension has no finite complete domain.
        reason: String,
        /// Deterministic subset policy used for collection.
        stratification: StratificationPolicy,
    },
}

impl DomainClassification {
    /// Returns the closed classification name without interpreting coverage.
    #[must_use]
    pub const fn kind(&self) -> DomainClassificationKind {
        match self {
            Self::FiniteEnumerated(_) => DomainClassificationKind::FiniteEnumerated,
            Self::FiniteSymbolic(_) => DomainClassificationKind::FiniteSymbolic,
            Self::Unbounded { .. } => DomainClassificationKind::Unbounded,
        }
    }
}

/// Classification kind used in aggregate manifest composition.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum DomainClassificationKind {
    /// Finite values are supplied by a canonical source.
    FiniteEnumerated,
    /// Finite values are represented by a factored proof model.
    FiniteSymbolic,
    /// Only a deterministic subset can be collected.
    Unbounded,
}

/// Metadata for a finite explicitly enumerated dimension.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FiniteEnumeratedDimension {
    /// Exact number of canonical values.
    pub cardinality: u64,
    /// Stable identity of the value source and ordering contract.
    pub value_source_identity: String,
}

/// Metadata for a finite factored symbolic dimension.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FiniteSymbolicDimension {
    /// Variables and their canonical finite value domains.
    pub variables: Vec<SymbolicVariableDomain>,
    /// Stable identity of the hard-constraint/proof system.
    pub proof_system_identity: String,
    /// Objective and tie policy, when this request is optimized.
    pub objective: Option<SymbolicObjectivePolicy>,
    /// Checked upper bound on legal assignments.
    pub domain_size_bound: u64,
}

/// One finite variable domain in a symbolic model.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SymbolicVariableDomain {
    /// Stable variable identity.
    pub variable_id: String,
    /// Canonically ordered values represented by this variable.
    pub values: Vec<String>,
}

/// Objective identity and tie handling for symbolic value-oracle requests.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SymbolicObjectivePolicy {
    /// Stable objective identity.
    pub objective_identity: String,
    /// Explicit policy for equal-valued solutions.
    pub tie_policy: SymbolicTiePolicy,
}

/// Tie policy used by a symbolic objective.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SymbolicTiePolicy {
    /// Return one canonical representative.
    CanonicalRepresentative,
    /// Return every optimal assignment; this remains a value-oracle result.
    AllOptimalTies,
}

/// One deterministic sampling stratum.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Stratum {
    /// Stable stratum identity and order key.
    pub identity: String,
    /// Requested sample count for this stratum.
    pub requested_count: u64,
}

/// Deterministic stratification policy for an unbounded dimension.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StratificationPolicy {
    /// Stable policy identity.
    pub policy_identity: String,
    /// Canonically ordered strata.
    pub strata: Vec<Stratum>,
}

/// One typed, canonically ordered dimension in an operator manifest.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DomainDimensionManifest {
    /// Stable dimension identity.
    pub dimension_id: String,
    /// Closed dimension classification and metadata.
    pub classification: DomainClassification,
}

/// Manifest for one registered operator.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorExhaustivenessManifest {
    /// Stable operator identity.
    pub operator_id: LnsOperatorId,
    /// Dimensions in canonical order.
    pub dimensions: Vec<DomainDimensionManifest>,
}

/// The registered operator identities expected by a manifest.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorRegistry {
    /// Operator IDs in registry order.
    pub operator_ids: Vec<LnsOperatorId>,
}

/// Versioned, validated description of every enabled operator domain.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ExhaustivenessManifest {
    /// Manifest schema version.
    pub schema_version: u16,
    /// Stable schema identity.
    pub schema_identity: String,
    /// Stable operator-registry identity.
    pub operator_registry_identity: String,
    /// Stable model/state identity.
    pub model_state_identity: String,
    /// Stable configuration identity.
    pub configuration_identity: String,
    /// Stable deterministic seed/work policy identity.
    pub work_policy_identity: String,
    /// Stable generator implementation identity.
    pub generator_identity: String,
    /// Stable canonical ordering identity.
    pub ordering_identity: String,
    /// Stable deduplication identity.
    pub deduplication_identity: String,
    /// Stable proof checker identity.
    pub proof_checker_identity: String,
    /// Stable sampling policy identity.
    pub sampling_policy_identity: String,
    /// Registry used to validate missing, duplicate, and unknown operators.
    pub registry: OperatorRegistry,
    /// Per-operator manifests in registry order.
    pub operators: Vec<OperatorExhaustivenessManifest>,
}

/// Aggregate constituent classifications, preserving manifest order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AggregateDomainComposition {
    /// Ordered closed classifications of all dimensions.
    pub constituents: Vec<DomainClassificationKind>,
}

/// Coverage eligibility derived from aggregate constituent classifications.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum AggregateCoverage {
    /// Finite constituents can be complete once certificates are supplied.
    FiniteOnly,
    /// An unbounded dimension forces sampled coverage.
    Sampled,
    /// Finite and unbounded constituents form a hybrid domain.
    Hybrid,
}

/// Classification derived by manifest validation; callers cannot assert it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ManifestClassification {
    /// Ordered constituent classifications.
    pub composition: AggregateDomainComposition,
    /// Derived coverage eligibility.
    pub coverage: AggregateCoverage,
}

/// Errors raised before enumeration work begins.
#[derive(Clone, Debug, Eq, PartialEq, Error, serde::Serialize)]
pub enum ExhaustivenessManifestValidationError {
    /// Schema is unsupported.
    #[error("unsupported exhaustiveness manifest schema {actual}")]
    UnsupportedSchema {
        /// Encountered schema version.
        actual: u16,
    },
    /// A required identity field is empty.
    #[error("manifest identity field `{field}` is empty")]
    EmptyIdentity {
        /// Identity field name.
        field: &'static str,
    },
    /// Registry operator IDs are duplicated.
    #[error("operator registry contains duplicate `{operator_id}`")]
    DuplicateRegistryOperator {
        /// Duplicated registry operator.
        operator_id: LnsOperatorId,
    },
    /// Manifest operator IDs are duplicated.
    #[error("manifest contains duplicate operator `{operator_id}`")]
    DuplicateManifestOperator {
        /// Duplicated manifest operator.
        operator_id: LnsOperatorId,
    },
    /// Manifest operator IDs differ from the registry.
    #[error("manifest operator set does not exactly match the operator registry")]
    OperatorSetMismatch,
    /// Operator order differs from registry order.
    #[error("manifest operator order does not match the operator registry")]
    OperatorOrderMismatch,
    /// An operator has no dimensions.
    #[error("operator `{operator_id}` has no domain dimensions")]
    EmptyDimensions {
        /// Operator without a dimension.
        operator_id: LnsOperatorId,
    },
    /// A dimension ID is duplicated.
    #[error("operator `{operator_id}` contains duplicate dimension `{dimension_id}`")]
    DuplicateDimension {
        /// Operator containing the duplicate.
        operator_id: LnsOperatorId,
        /// Duplicated dimension identity.
        dimension_id: String,
    },
    /// A required dimension identity is empty.
    #[error("operator `{operator_id}` contains an empty dimension identity")]
    EmptyDimensionIdentity {
        /// Operator containing the empty identity.
        operator_id: LnsOperatorId,
    },
    /// A typed domain field is invalid.
    #[error("invalid domain metadata: {message}")]
    InvalidDomainMetadata {
        /// Structured validation detail.
        message: String,
    },
    /// Canonical identity serialization failed.
    #[error("failed to serialize manifest identity: {message}")]
    IdentitySerialization {
        /// Serialization detail.
        message: String,
    },
}

impl ExhaustivenessManifest {
    /// Validates closed classification, identities, and registry coverage.
    ///
    /// ```ignore
    /// let classification = manifest.validate()?;
    /// assert_eq!(classification.composition.constituents.len(), 2);
    /// ```
    #[expect(
        clippy::too_many_lines,
        reason = "one manifest validation boundary prevents unvalidated intermediate classifications"
    )]
    pub fn validate(
        &self,
    ) -> Result<ManifestClassification, ExhaustivenessManifestValidationError> {
        if self.schema_version != EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION {
            return Err(ExhaustivenessManifestValidationError::UnsupportedSchema {
                actual: self.schema_version,
            });
        }
        for (field, value) in [
            ("schema_identity", self.schema_identity.as_str()),
            (
                "operator_registry_identity",
                self.operator_registry_identity.as_str(),
            ),
            ("model_state_identity", self.model_state_identity.as_str()),
            (
                "configuration_identity",
                self.configuration_identity.as_str(),
            ),
            ("work_policy_identity", self.work_policy_identity.as_str()),
            ("generator_identity", self.generator_identity.as_str()),
            ("ordering_identity", self.ordering_identity.as_str()),
            (
                "deduplication_identity",
                self.deduplication_identity.as_str(),
            ),
            (
                "proof_checker_identity",
                self.proof_checker_identity.as_str(),
            ),
            (
                "sampling_policy_identity",
                self.sampling_policy_identity.as_str(),
            ),
        ] {
            if value.trim().is_empty() {
                return Err(ExhaustivenessManifestValidationError::EmptyIdentity { field });
            }
        }

        validate_operator_ids(&self.registry.operator_ids, |operator_id| {
            ExhaustivenessManifestValidationError::DuplicateRegistryOperator { operator_id }
        })?;
        validate_operator_ids(
            &self
                .operators
                .iter()
                .map(|entry| entry.operator_id.clone())
                .collect::<Vec<_>>(),
            |operator_id| ExhaustivenessManifestValidationError::DuplicateManifestOperator {
                operator_id,
            },
        )?;
        if self.registry.operator_ids.len() != self.operators.len()
            || !self
                .registry
                .operator_ids
                .iter()
                .all(|id| self.operators.iter().any(|entry| entry.operator_id == *id))
        {
            return Err(ExhaustivenessManifestValidationError::OperatorSetMismatch);
        }
        if self
            .operators
            .iter()
            .zip(&self.registry.operator_ids)
            .any(|(entry, id)| entry.operator_id != *id)
        {
            return Err(ExhaustivenessManifestValidationError::OperatorOrderMismatch);
        }

        let mut constituents = Vec::new();
        for operator in &self.operators {
            if operator.dimensions.is_empty() {
                return Err(ExhaustivenessManifestValidationError::EmptyDimensions {
                    operator_id: operator.operator_id.clone(),
                });
            }
            let mut dimension_ids = BTreeSet::new();
            for dimension in &operator.dimensions {
                if dimension.dimension_id.trim().is_empty() {
                    return Err(
                        ExhaustivenessManifestValidationError::EmptyDimensionIdentity {
                            operator_id: operator.operator_id.clone(),
                        },
                    );
                }
                if !dimension_ids.insert(dimension.dimension_id.clone()) {
                    return Err(ExhaustivenessManifestValidationError::DuplicateDimension {
                        operator_id: operator.operator_id.clone(),
                        dimension_id: dimension.dimension_id.clone(),
                    });
                }
                validate_dimension(&dimension.classification)?;
                constituents.push(dimension.classification.kind());
            }
        }
        let has_unbounded = constituents.contains(&DomainClassificationKind::Unbounded);
        let has_finite = constituents.iter().any(|kind| {
            matches!(
                kind,
                DomainClassificationKind::FiniteEnumerated
                    | DomainClassificationKind::FiniteSymbolic
            )
        });
        let coverage = match (has_finite, has_unbounded) {
            (true, true) => AggregateCoverage::Hybrid,
            (false, true) => AggregateCoverage::Sampled,
            _ => AggregateCoverage::FiniteOnly,
        };
        Ok(ManifestClassification {
            composition: AggregateDomainComposition { constituents },
            coverage,
        })
    }

    /// Computes a portable identity digest after validating this manifest.
    pub fn identity_digest(
        &self,
    ) -> Result<CanonicalIdentityDigest, ExhaustivenessManifestValidationError> {
        self.validate()?;
        let bytes = serde_json::to_vec(self).map_err(|error| {
            ExhaustivenessManifestValidationError::IdentitySerialization {
                message: error.to_string(),
            }
        })?;
        let mut hasher = Hasher::new();
        hasher.update(b"constraint-solver/exhaustiveness-manifest/v1");
        hasher.update(&bytes);
        Ok(CanonicalIdentityDigest(*hasher.finalize().as_bytes()))
    }
}
