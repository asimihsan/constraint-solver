// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Validation helpers kept separate from the manifest data model.

use std::collections::BTreeSet;

use super::{DomainClassification, ExhaustivenessManifestValidationError};
use crate::LnsOperatorId;

pub(super) fn validate_operator_ids<E>(
    ids: &[LnsOperatorId],
    duplicate: impl Fn(LnsOperatorId) -> E,
) -> Result<(), E> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if id.as_str().trim().is_empty() || !seen.insert(id.clone()) {
            return Err(duplicate(id.clone()));
        }
    }
    Ok(())
}

pub(super) fn validate_dimension(
    classification: &DomainClassification,
) -> Result<(), ExhaustivenessManifestValidationError> {
    let invalid = |message: &str| {
        Err(
            ExhaustivenessManifestValidationError::InvalidDomainMetadata {
                message: message.to_owned(),
            },
        )
    };
    match classification {
        DomainClassification::FiniteEnumerated(dimension) => {
            if dimension.value_source_identity.trim().is_empty() {
                invalid("finite-enumerated value source identity is empty")
            } else {
                Ok(())
            }
        }
        DomainClassification::FiniteSymbolic(dimension) => {
            if dimension.proof_system_identity.trim().is_empty() {
                return invalid("symbolic proof identity is empty");
            }
            if dimension.variables.is_empty() {
                return invalid("symbolic dimension has no variables");
            }
            let mut ids = BTreeSet::new();
            let mut cartesian_size = 1_u64;
            for variable in &dimension.variables {
                if variable.variable_id.trim().is_empty() || variable.values.is_empty() {
                    return invalid("symbolic variable has an empty identity or domain");
                }
                if !ids.insert(variable.variable_id.clone()) {
                    return invalid("symbolic variable identities must be unique");
                }
                let mut values = BTreeSet::new();
                for value in &variable.values {
                    if value.is_empty() || !values.insert(value) {
                        return invalid("symbolic variable values must be non-empty and unique");
                    }
                }
                let value_count = u64::try_from(variable.values.len()).map_err(|_error| {
                    ExhaustivenessManifestValidationError::InvalidDomainMetadata {
                        message: "symbolic domain size exceeds u64".to_owned(),
                    }
                })?;
                cartesian_size = cartesian_size.checked_mul(value_count).ok_or_else(|| {
                    ExhaustivenessManifestValidationError::InvalidDomainMetadata {
                        message: "symbolic Cartesian domain size overflowed".to_owned(),
                    }
                })?;
            }
            if dimension.domain_size_bound != cartesian_size {
                return invalid(
                    "symbolic domain-size bound must equal the checked Cartesian upper bound",
                );
            }
            if dimension
                .objective
                .as_ref()
                .is_some_and(|objective| objective.objective_identity.trim().is_empty())
            {
                return invalid("symbolic objective identity is empty");
            }
            Ok(())
        }
        DomainClassification::Unbounded {
            reason,
            stratification,
        } => {
            if reason.trim().is_empty()
                || stratification.policy_identity.trim().is_empty()
                || stratification.strata.is_empty()
            {
                return invalid("unbounded reason, policy, and strata are required");
            }
            let mut ids = BTreeSet::new();
            for stratum in &stratification.strata {
                if stratum.identity.trim().is_empty() || !ids.insert(stratum.identity.clone()) {
                    return invalid("unbounded strata must have unique identities");
                }
            }
            Ok(())
        }
    }
}
