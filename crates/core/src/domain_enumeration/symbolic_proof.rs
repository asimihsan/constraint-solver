// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Validated symbolic CP requests and non-authoritative backend evidence.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{CpAssignment, CpModel, EntityId};

use super::{
    CanonicalIdentityDigest, CertificateDigest, CompletionCertificate, DomainClassification,
    DomainScope, ExhaustivenessManifest, OracleContextDigest, OracleValidationContext,
    SymbolicObjectivePolicy, SymbolicRequestRole,
};

mod assignment_iterator;
mod backend_spi;
mod checker;
mod digest;
mod evidence;
mod stream_state;
pub use backend_spi::{
    StreamingSymbolicDomainProofBackend, SymbolicDomainProofBackend, SymbolicProofBackendError,
    SymbolicProofCheckpoint, SymbolicProofRunDisposition, SymbolicProofStreamRunDisposition,
};
pub use checker::{
    CheckedSymbolicCompletion, ExhaustiveSymbolicProofChecker, SymbolicProjectionAccounting,
    SymbolicProofCheckError,
};
use digest::{digest_serialized, hex_digest};
pub use evidence::{
    RawSymbolicAssignment, RawSymbolicProofEvidence, RawSymbolicProofStatus,
    RawSymbolicProofStreamEvidence, SymbolicAssignmentRejection, SymbolicOrderedProjection,
    SymbolicProjectedValue, SymbolicProjectionDecision, SymbolicProjectionEvaluator,
    SymbolicProofStreamDigest,
};
pub use stream_state::StreamingProofStats;

/// Exact symbolic-to-CP value correspondence for one variable.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SymbolicValueBinding {
    symbolic_variable_id: String,
    cp_variable_id: EntityId,
    values: Vec<(String, i64)>,
}

impl SymbolicValueBinding {
    /// Collects one ordered symbolic-to-integer value mapping.
    #[must_use]
    pub fn new<S, C, I, V>(symbolic_variable_id: S, cp_variable_id: C, values: I) -> Self
    where
        S: Into<String>,
        C: Into<EntityId>,
        I: IntoIterator<Item = (V, i64)>,
        V: Into<String>,
    {
        Self {
            symbolic_variable_id: symbolic_variable_id.into(),
            cp_variable_id: cp_variable_id.into(),
            values: values
                .into_iter()
                .map(|(value, integer)| (value.into(), integer))
                .collect(),
        }
    }
}

/// Assignment-blocking semantics required from the exact backend.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SymbolicBlockingPolicy {
    /// Block every full CP assignment, then de-duplicate checked projections.
    FullAssignment,
}

/// Deterministic replay and solution-order contract.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SymbolicReplayPolicy {
    identity: String,
}

impl SymbolicReplayPolicy {
    /// Creates a named non-empty replay contract.
    pub fn new(identity_input: impl Into<String>) -> Result<Self, SymbolicRequestValidationError> {
        let identity = identity_input.into();
        if identity.trim().is_empty() {
            return Err(SymbolicRequestValidationError::EmptyIdentity {
                field: "replay_policy",
            });
        }
        Ok(Self { identity })
    }
}

/// Unvalidated symbolic proof request.
#[derive(Clone, Debug)]
pub struct SymbolicCpRequest {
    manifest: ExhaustivenessManifest,
    context_manifest_identity: CanonicalIdentityDigest,
    context_digest: OracleContextDigest,
    scope: DomainScope,
    model: CpModel,
    bindings: Vec<SymbolicValueBinding>,
    role: SymbolicRequestRole,
    projection_variables: Vec<String>,
    blocking_policy: SymbolicBlockingPolicy,
    replay_policy: SymbolicReplayPolicy,
}

impl SymbolicCpRequest {
    /// Binds a symbolic manifest constituent to one portable CP model.
    #[expect(
        clippy::too_many_arguments,
        reason = "all fields are required authority bindings"
    )]
    #[must_use]
    pub fn new(
        manifest: &ExhaustivenessManifest,
        context: &OracleValidationContext,
        scope: DomainScope,
        model: CpModel,
        bindings: Vec<SymbolicValueBinding>,
        role: SymbolicRequestRole,
        projection_variables: Vec<String>,
        blocking_policy: SymbolicBlockingPolicy,
        replay_policy: SymbolicReplayPolicy,
    ) -> Self {
        Self {
            manifest: manifest.clone(),
            context_manifest_identity: context.manifest_identity().clone(),
            context_digest: context
                .digest()
                .unwrap_or_else(|_error| OracleContextDigest::invalid()),
            scope,
            model,
            bindings,
            role,
            projection_variables,
            blocking_policy,
            replay_policy,
        }
    }

    /// Validates every cross-model identity and bijection before solving.
    pub fn validate(self) -> Result<ValidatedSymbolicCpRequest, SymbolicRequestValidationError> {
        self.manifest
            .validate()
            .map_err(|error| SymbolicRequestValidationError::Manifest {
                message: error.to_string(),
            })?;
        self.model
            .validate()
            .map_err(|error| SymbolicRequestValidationError::Model {
                message: error.to_string(),
            })?;
        if self.context_digest.is_invalid() {
            return Err(SymbolicRequestValidationError::Context);
        }
        let dimension = symbolic_dimension(&self.manifest, &self.scope)?;
        validate_bindings(dimension, &self.model, &self.bindings)?;
        validate_projection(&self.bindings, &self.projection_variables)?;
        let objective = match self.role {
            SymbolicRequestRole::ValueOracle => Some(
                dimension
                    .objective
                    .clone()
                    .ok_or(SymbolicRequestValidationError::MissingObjective)?,
            ),
            SymbolicRequestRole::ExhaustiveTree => dimension.objective.clone(),
        };
        let manifest_identity = self.manifest.identity_digest().map_err(|error| {
            SymbolicRequestValidationError::Manifest {
                message: error.to_string(),
            }
        })?;
        if self.context_manifest_identity != manifest_identity {
            return Err(SymbolicRequestValidationError::ContextManifestMismatch);
        }
        let mut validated = ValidatedSymbolicCpRequest {
            manifest_identity,
            context_digest: self.context_digest,
            scope: self.scope,
            model: self.model,
            bindings: self.bindings,
            role: self.role,
            objective,
            projection_variables: self.projection_variables,
            blocking_policy: self.blocking_policy,
            replay_policy: self.replay_policy,
            checker_identity: self.manifest.proof_checker_identity,
            projection_identity: self.manifest.deduplication_identity,
            request_digest: CertificateDigest::new([0; 32]),
        };
        validated.request_digest = digest_serialized(
            b"constraint-solver/symbolic-cp-request/v1",
            &validated.digest_projection(),
        )?;
        Ok(validated)
    }
}

/// Opaque request that passed manifest, model, and bijection validation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedSymbolicCpRequest {
    manifest_identity: CanonicalIdentityDigest,
    context_digest: OracleContextDigest,
    scope: DomainScope,
    model: CpModel,
    bindings: Vec<SymbolicValueBinding>,
    role: SymbolicRequestRole,
    objective: Option<SymbolicObjectivePolicy>,
    projection_variables: Vec<String>,
    blocking_policy: SymbolicBlockingPolicy,
    replay_policy: SymbolicReplayPolicy,
    checker_identity: String,
    projection_identity: String,
    request_digest: CertificateDigest,
}

#[derive(Serialize)]
struct RequestDigestProjection<'request> {
    manifest_identity: &'request CanonicalIdentityDigest,
    context_digest: &'request OracleContextDigest,
    scope: &'request DomainScope,
    model: &'request CpModel,
    bindings: &'request [SymbolicValueBinding],
    role: SymbolicRequestRole,
    objective: &'request Option<SymbolicObjectivePolicy>,
    projection_variables: &'request [String],
    blocking_policy: SymbolicBlockingPolicy,
    replay_policy: &'request SymbolicReplayPolicy,
    checker_identity: &'request str,
    projection_identity: &'request str,
}

impl ValidatedSymbolicCpRequest {
    fn digest_projection(&self) -> RequestDigestProjection<'_> {
        RequestDigestProjection {
            manifest_identity: &self.manifest_identity,
            context_digest: &self.context_digest,
            scope: &self.scope,
            model: &self.model,
            bindings: &self.bindings,
            role: self.role,
            objective: &self.objective,
            projection_variables: &self.projection_variables,
            blocking_policy: self.blocking_policy,
            replay_policy: &self.replay_policy,
            checker_identity: &self.checker_identity,
            projection_identity: &self.projection_identity,
        }
    }

    /// Returns the portable CP model, immutable after validation.
    #[must_use]
    pub const fn model(&self) -> &CpModel {
        &self.model
    }

    /// Returns the requested proof role.
    #[must_use]
    pub const fn role(&self) -> SymbolicRequestRole {
        self.role
    }

    /// Returns the canonical request identity.
    #[must_use]
    pub const fn request_digest(&self) -> &CertificateDigest {
        &self.request_digest
    }

    /// Returns the independently declared proof-checker identity.
    #[must_use]
    pub fn checker_identity(&self) -> &str {
        &self.checker_identity
    }

    /// Returns the bound constituent scope.
    #[must_use]
    pub const fn scope(&self) -> &DomainScope {
        &self.scope
    }

    pub(super) const fn manifest_identity(&self) -> &CanonicalIdentityDigest {
        &self.manifest_identity
    }

    pub(super) const fn objective(&self) -> Option<&SymbolicObjectivePolicy> {
        self.objective.as_ref()
    }

    pub(super) fn projection_identity(&self) -> &str {
        &self.projection_identity
    }

    pub(super) fn symbolic_assignment(
        &self,
        assignment: &CpAssignment,
    ) -> Result<BTreeMap<String, String>, SymbolicProofCheckError> {
        self.bindings
            .iter()
            .map(|binding| {
                let value = assignment
                    .get(&binding.cp_variable_id)
                    .ok_or(SymbolicProofCheckError::InvalidAssignment)?;
                let symbolic = binding
                    .values
                    .iter()
                    .find_map(|(symbolic, integer)| (*integer == value).then_some(symbolic.clone()))
                    .ok_or(SymbolicProofCheckError::InvalidAssignment)?;
                Ok((binding.symbolic_variable_id.clone(), symbolic))
            })
            .collect()
    }

    pub(super) fn ordered_projection(
        &self,
        assignment: &BTreeMap<String, String>,
    ) -> Result<SymbolicOrderedProjection, SymbolicProofCheckError> {
        let values = self
            .projection_variables
            .iter()
            .map(
                |variable_id| -> Result<SymbolicProjectedValue, SymbolicProofCheckError> {
                    let value = assignment
                        .get(variable_id)
                        .ok_or(SymbolicProofCheckError::InvalidAssignment)?;
                    Ok(SymbolicProjectedValue::new(
                        variable_id.clone(),
                        value.clone(),
                    ))
                },
            )
            .collect::<Result<Vec<_>, _>>()?;
        Ok(SymbolicOrderedProjection::new(values))
    }

    pub(super) fn model_identity(&self) -> Result<String, SymbolicProofCheckError> {
        Ok(hex_digest(digest_serialized(
            b"constraint-solver/cp-model/v1",
            &self.model,
        )?))
    }
}

/// Symbolic request construction failures.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum SymbolicRequestValidationError {
    /// Required identity is empty.
    #[error("symbolic request identity `{field}` is empty")]
    EmptyIdentity {
        /// Empty field.
        field: &'static str,
    },
    /// Manifest failed validation.
    #[error("invalid manifest: {message}")]
    Manifest {
        /// Manifest diagnostic.
        message: String,
    },
    /// CP model failed validation.
    #[error("invalid CP model: {message}")]
    Model {
        /// Model diagnostic.
        message: String,
    },
    /// Context could not be bound.
    #[error("oracle context could not be bound")]
    Context,
    /// Context was validated against another manifest.
    #[error("oracle context manifest identity differs from the symbolic request manifest")]
    ContextManifestMismatch,
    /// Scope does not name one symbolic constituent.
    #[error("scope does not identify a finite-symbolic manifest dimension")]
    WrongScope,
    /// Symbolic and CP variables/values are not an exact bijection.
    #[error("symbolic-to-CP bindings are not an exact ordered bijection")]
    InvalidBijection,
    /// Projection variables are empty, duplicated, or unknown.
    #[error("projection variables must be a non-empty unique symbolic subset")]
    InvalidProjection,
    /// A value-oracle request has no objective contract.
    #[error("value-oracle request requires a symbolic objective policy")]
    MissingObjective,
    /// Canonical encoding failed.
    #[error("symbolic request serialization failed: {message}")]
    Serialization {
        /// Serialization diagnostic.
        message: String,
    },
}

fn symbolic_dimension<'manifest>(
    manifest: &'manifest ExhaustivenessManifest,
    scope: &DomainScope,
) -> Result<&'manifest super::FiniteSymbolicDimension, SymbolicRequestValidationError> {
    manifest
        .operators
        .iter()
        .find(|operator| operator.operator_id.as_ref() == scope.operator_id())
        .and_then(|operator| {
            operator
                .dimensions
                .iter()
                .find(|dimension| dimension.dimension_id == scope.dimension_id())
        })
        .and_then(|dimension| match &dimension.classification {
            DomainClassification::FiniteSymbolic(symbolic) => Some(symbolic),
            DomainClassification::FiniteEnumerated(_) | DomainClassification::Unbounded { .. } => {
                None
            }
        })
        .ok_or(SymbolicRequestValidationError::WrongScope)
}

fn validate_bindings(
    dimension: &super::FiniteSymbolicDimension,
    model: &CpModel,
    bindings: &[SymbolicValueBinding],
) -> Result<(), SymbolicRequestValidationError> {
    if bindings.len() != dimension.variables.len() || bindings.len() != model.variables.len() {
        return Err(SymbolicRequestValidationError::InvalidBijection);
    }
    for ((symbolic, binding), cp) in dimension
        .variables
        .iter()
        .zip(bindings)
        .zip(&model.variables)
    {
        let symbolic_values = binding
            .values
            .iter()
            .map(|(value, _integer)| value)
            .collect::<Vec<_>>();
        let integer_values = binding
            .values
            .iter()
            .map(|(_value, integer)| *integer)
            .collect::<Vec<_>>();
        if binding.symbolic_variable_id != symbolic.variable_id
            || binding.cp_variable_id != cp.id
            || symbolic_values != symbolic.values.iter().collect::<Vec<_>>()
            || integer_values != cp.domain
        {
            return Err(SymbolicRequestValidationError::InvalidBijection);
        }
    }
    Ok(())
}

fn validate_projection(
    bindings: &[SymbolicValueBinding],
    projection: &[String],
) -> Result<(), SymbolicRequestValidationError> {
    let known = bindings
        .iter()
        .map(|binding| binding.symbolic_variable_id.as_str())
        .collect::<BTreeSet<_>>();
    let requested = projection
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    if projection.is_empty() || requested.len() != projection.len() || !requested.is_subset(&known)
    {
        return Err(SymbolicRequestValidationError::InvalidProjection);
    }
    let mut previous = None;
    for variable in projection {
        let position = bindings
            .iter()
            .position(|binding| binding.symbolic_variable_id == *variable)
            .ok_or(SymbolicRequestValidationError::InvalidProjection)?;
        if previous.is_some_and(|prior| position <= prior) {
            return Err(SymbolicRequestValidationError::InvalidProjection);
        }
        previous = Some(position);
    }
    Ok(())
}
