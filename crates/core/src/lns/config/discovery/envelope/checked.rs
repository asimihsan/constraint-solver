// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Checked construction helpers for serialized discovery envelopes.

use super::{
    LNS_CONFIG_DISCOVERY_SCHEMA_VERSION, LnsConfigConstraintDescriptor, LnsConfigConstraintId,
    LnsConfigConstraintOperandScope, LnsConfigDiscoveryError, LnsConfigFieldSchema, LnsConfigPath,
    ResolvedLnsConfigOccurrence,
};
use crate::lns::config::rules::canonical_constraint_descriptor;

pub(super) fn ensure_unique_paths<'path>(
    paths: impl IntoIterator<Item = &'path LnsConfigPath>,
) -> Result<(), LnsConfigDiscoveryError> {
    let mut previous = None;
    for path in paths {
        if previous == Some(path) {
            return Err(LnsConfigDiscoveryError::DuplicatePath { path: path.clone() });
        }
        previous = Some(path);
    }
    Ok(())
}

pub(super) fn ensure_unique_constraint_ids(
    constraints: &[LnsConfigConstraintDescriptor],
) -> Result<(), LnsConfigDiscoveryError> {
    for (left, right) in constraints.iter().zip(constraints.iter().skip(1)) {
        if left.id == right.id {
            return Err(LnsConfigDiscoveryError::DuplicateConstraintId {
                id: left.id.clone(),
            });
        }
    }
    Ok(())
}

pub(super) fn ensure_reciprocal_constraint_topology(
    fields: &[LnsConfigFieldSchema],
    constraints: &[LnsConfigConstraintDescriptor],
) -> Result<(), LnsConfigDiscoveryError> {
    for descriptor in constraints
        .iter()
        .filter(|descriptor| !descriptor.operands.is_empty())
    {
        for operand in descriptor
            .operands
            .iter()
            .filter(|operand| operand.scope == LnsConfigConstraintOperandScope::IncludedTemplate)
        {
            let field = fields
                .iter()
                .find(|field| field.path == operand.path)
                .ok_or_else(|| LnsConfigDiscoveryError::InvalidConstraintTopology {
                    id: descriptor.id.clone(),
                    path: operand.path.clone(),
                })?;
            if !field.constraint_ids.contains(&descriptor.id) {
                return Err(LnsConfigDiscoveryError::InvalidConstraintTopology {
                    id: descriptor.id.clone(),
                    path: operand.path.clone(),
                });
            }
        }
        for field in fields
            .iter()
            .filter(|field| field.constraint_ids.contains(&descriptor.id))
        {
            if !descriptor.operands.iter().any(|operand| {
                operand.scope == LnsConfigConstraintOperandScope::IncludedTemplate
                    && operand.path == field.path
            }) {
                return Err(LnsConfigDiscoveryError::InvalidConstraintTopology {
                    id: descriptor.id.clone(),
                    path: field.path.clone(),
                });
            }
        }
    }
    Ok(())
}

pub(super) fn ensure_canonical_constraint_descriptors(
    constraints: &[LnsConfigConstraintDescriptor],
) -> Result<(), LnsConfigDiscoveryError> {
    for actual in constraints {
        let Some(expected) = canonical_constraint_descriptor(&actual.id) else {
            return Err(noncanonical(&actual.id));
        };
        if actual.kind != expected.kind
            || actual.description != expected.description
            || actual.operands.len() != expected.operands.len()
        {
            return Err(noncanonical(&actual.id));
        }
        let mut prefix = None;
        for (actual_operand, expected_operand) in
            actual.operands.iter().zip(expected.operands.iter())
        {
            if actual_operand.role != expected_operand.role
                || actual_operand.path.segments().len() < expected_operand.path.segments().len()
            {
                return Err(noncanonical(&actual.id));
            }
            let prefix_len =
                actual_operand.path.segments().len() - expected_operand.path.segments().len();
            let (actual_prefix, actual_suffix) =
                actual_operand.path.segments().split_at(prefix_len);
            if actual_suffix != expected_operand.path.segments()
                || prefix
                    .as_ref()
                    .is_some_and(|known: &LnsConfigPath| known.segments() != actual_prefix)
            {
                return Err(noncanonical(&actual.id));
            }
            prefix.get_or_insert_with(|| LnsConfigPath::new(actual_prefix.iter().cloned()));
        }
    }
    Ok(())
}

fn noncanonical(id: &LnsConfigConstraintId) -> LnsConfigDiscoveryError {
    LnsConfigDiscoveryError::NonCanonicalConstraintDescriptor { id: id.clone() }
}

pub(super) const fn ensure_supported_schema_version(
    schema_version: u32,
) -> Result<(), LnsConfigDiscoveryError> {
    if schema_version == LNS_CONFIG_DISCOVERY_SCHEMA_VERSION {
        Ok(())
    } else {
        Err(LnsConfigDiscoveryError::UnsupportedSchemaVersion {
            expected: LNS_CONFIG_DISCOVERY_SCHEMA_VERSION,
            actual: schema_version,
        })
    }
}

pub(super) fn ensure_consistent_occurrence(
    occurrence: &ResolvedLnsConfigOccurrence,
) -> Result<(), LnsConfigDiscoveryError> {
    let expected = occurrence
        .differs_from_default()
        .then_some(occurrence.configured_value());
    if occurrence.non_default_configured_value() == expected {
        Ok(())
    } else {
        Err(LnsConfigDiscoveryError::InconsistentResolvedOccurrence {
            path: occurrence.path().clone(),
        })
    }
}

pub(super) fn is_lowercase_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
