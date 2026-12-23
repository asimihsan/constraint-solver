// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shared fail-closed predecision domain validation helpers.

use blake3::Hasher;
use serde::Serialize;

use super::{
    PREDECISION_DOMAIN_SCHEMA_VERSION, PredecisionDomainDigest, PredecisionDomainDisposition,
    PredecisionDomainValidationError, PredecisionFactoredParameter, PredecisionFactoredVariable,
    PredecisionHardConstraint, PredecisionStateRef, ProofScope,
};
use crate::{
    CompletionCertificate, DomainClassification, ExhaustivenessManifest, LnsOperatorAction,
    ValidatedCompletionCertificate,
};

pub(super) fn validate_action(
    action: &LnsOperatorAction,
) -> Result<(), PredecisionDomainValidationError> {
    action.validate().map_err(Into::into)
}

pub(super) fn factored_scope(
    manifest: &ExhaustivenessManifest,
    action: &LnsOperatorAction,
) -> Result<ProofScope, PredecisionDomainValidationError> {
    let operator = manifest
        .operators
        .iter()
        .find(|operator| operator.operator_id == action.operator_id)
        .ok_or(PredecisionDomainValidationError::ActionNotInManifest)?;
    if operator.dimensions.len() != 1 {
        return Ok(ProofScope::WholeManifest);
    }
    crate::DomainScope::new(
        operator.operator_id.to_string(),
        operator.dimensions[0].dimension_id.clone(),
    )
    .map(ProofScope::Constituent)
    .map_err(|_error| PredecisionDomainValidationError::ActionNotInManifest)
}

pub(super) fn certified_scope_for_action(
    manifest: &ExhaustivenessManifest,
    action: &LnsOperatorAction,
    certificate: &ValidatedCompletionCertificate,
) -> Result<ProofScope, PredecisionDomainValidationError> {
    let operator = manifest
        .operators
        .iter()
        .find(|operator| operator.operator_id == action.operator_id)
        .ok_or(PredecisionDomainValidationError::ActionNotInManifest)?;
    let scope = if matches!(
        certificate.evidence(),
        CompletionCertificate::SymbolicValueOptimality(_)
    ) {
        ProofScope::Constituent(
            certificate
                .scope()
                .cloned()
                .ok_or(PredecisionDomainValidationError::ActionNotInManifest)?,
        )
    } else {
        certificate
            .projected_domain_claim()
            .map_or(ProofScope::WholeManifest, |claim| {
                ProofScope::Constituent(claim.scope().clone())
            })
    };
    match &scope {
        ProofScope::Constituent(constituent)
            if constituent.operator_id() == action.operator_id.as_str()
                && operator
                    .dimensions
                    .iter()
                    .any(|dimension| dimension.dimension_id == constituent.dimension_id()) =>
        {
            Ok(scope)
        }
        ProofScope::WholeManifest
            if manifest.operators.len() == 1
                && manifest.registry.operator_ids.len() == 1
                && manifest.registry.operator_ids[0] == action.operator_id =>
        {
            Ok(scope)
        }
        ProofScope::Constituent(_) | ProofScope::WholeManifest => {
            Err(PredecisionDomainValidationError::ActionNotInManifest)
        }
    }
}

pub(super) fn validate_certified_factored_model(
    manifest: &ExhaustivenessManifest,
    action: &LnsOperatorAction,
    variables: &[PredecisionFactoredVariable],
    parameters: &[PredecisionFactoredParameter],
    hard_constraints: &[PredecisionHardConstraint],
    disposition: &PredecisionDomainDisposition,
) -> Result<(), PredecisionDomainValidationError> {
    if !matches!(disposition, PredecisionDomainDisposition::Certified { .. }) {
        return Ok(());
    }
    let operator = manifest
        .operators
        .iter()
        .find(|operator| operator.operator_id == action.operator_id)
        .ok_or(PredecisionDomainValidationError::ActionNotInManifest)?;
    let expected_variables = operator
        .dimensions
        .iter()
        .flat_map(|dimension| {
            if let DomainClassification::FiniteSymbolic(symbolic) = &dimension.classification {
                symbolic
                    .variables
                    .iter()
                    .map(|variable| (dimension.dimension_id.as_str(), variable))
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            }
        })
        .collect::<Vec<_>>();
    let variables_match = variables.len() == expected_variables.len()
        && variables.iter().zip(expected_variables).all(
            |(actual, (expected_dimension, expected_variable))| {
                actual.dimension_id == expected_dimension
                    && actual.variable_id == expected_variable.variable_id
                    && actual.values == expected_variable.values
            },
        );
    if !variables_match || !parameters.is_empty() || !hard_constraints.is_empty() {
        return Err(PredecisionDomainValidationError::FactoredModelAuthorityMismatch);
    }
    Ok(())
}

pub(super) fn validate_envelope(
    schema_version: u32,
    state: &PredecisionStateRef,
    ordering_identity: &str,
) -> Result<(), PredecisionDomainValidationError> {
    if schema_version != PREDECISION_DOMAIN_SCHEMA_VERSION {
        return Err(PredecisionDomainValidationError::UnsupportedSchema {
            actual: schema_version,
        });
    }
    state.validate()?;
    if ordering_identity.trim().is_empty() {
        return Err(PredecisionDomainValidationError::EmptyIdentity);
    }
    Ok(())
}

pub(super) fn validate_ordinals(
    ordinals: impl IntoIterator<Item = u64>,
) -> Result<(), PredecisionDomainValidationError> {
    for (expected, actual) in ordinals.into_iter().enumerate() {
        if u64::try_from(expected).ok() != Some(actual) {
            return Err(PredecisionDomainValidationError::NonCanonicalOrder);
        }
    }
    Ok(())
}

pub(super) fn validate_unique_nonempty<'value>(
    values: impl IntoIterator<Item = &'value str>,
) -> Result<(), PredecisionDomainValidationError> {
    let mut seen = std::collections::BTreeSet::new();
    for value in values {
        if value.trim().is_empty() {
            return Err(PredecisionDomainValidationError::EmptyIdentity);
        }
        if !seen.insert(value) {
            return Err(PredecisionDomainValidationError::DuplicateMember);
        }
    }
    Ok(())
}

pub(super) fn count(value: usize) -> Result<u64, PredecisionDomainValidationError> {
    u64::try_from(value).map_err(|_error| PredecisionDomainValidationError::CountMismatch)
}

pub(super) fn digest(
    value: &impl Serialize,
) -> Result<PredecisionDomainDigest, PredecisionDomainValidationError> {
    let bytes = serde_json::to_vec(value).map_err(|error| {
        PredecisionDomainValidationError::Serialization {
            message: error.to_string(),
        }
    })?;
    let mut hasher = Hasher::new();
    hasher.update(b"constraint-solver/predecision-domain/v1");
    hasher.update(&bytes);
    Ok(PredecisionDomainDigest::from_bytes(
        *hasher.finalize().as_bytes(),
    ))
}
