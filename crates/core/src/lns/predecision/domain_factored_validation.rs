// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Validation internals for dimension-scoped factored predecision domains.

use super::{
    PREDECISION_DOMAIN_SCHEMA_VERSION, PredecisionDomainDisposition,
    PredecisionDomainValidationError, PredecisionFactoredDomain, digest, validate_unique_nonempty,
    validation::{factored_scope, validate_action, validate_certified_factored_model},
};

#[expect(
    clippy::multiple_inherent_impl,
    reason = "factored validation is split to keep the domain model bounded"
)]
impl PredecisionFactoredDomain {
    pub(super) fn validate_without_digest(&self) -> Result<(), PredecisionDomainValidationError> {
        if self.schema_version != PREDECISION_DOMAIN_SCHEMA_VERSION {
            return Err(PredecisionDomainValidationError::UnsupportedSchema {
                actual: self.schema_version,
            });
        }
        self.state.validate()?;
        validate_action(&self.selected_action)?;
        let manifest_classification = self.manifest.validate()?;
        if manifest_classification != self.classification {
            return Err(PredecisionDomainValidationError::ManifestClassificationMismatch);
        }
        if !self
            .manifest
            .registry
            .operator_ids
            .contains(&self.selected_action.operator_id)
        {
            return Err(PredecisionDomainValidationError::ActionNotInManifest);
        }
        let _manifest_identity = self.manifest.identity_digest()?;
        validate_certified_factored_model(
            &self.manifest,
            &self.selected_action,
            &self.variables,
            &self.parameters,
            &self.hard_constraints,
            &self.disposition,
        )?;
        self.validate_variables()?;
        validate_unique_nonempty(
            self.parameters
                .iter()
                .map(|value| value.parameter_id.as_str()),
        )?;
        validate_unique_nonempty(
            self.hard_constraints
                .iter()
                .map(|value| value.constraint_id.as_str()),
        )?;
        self.validate_constraint_incidence()?;
        self.disposition
            .validate_count(self.retained_action_count)?;
        Ok(())
    }

    fn validate_variables(&self) -> Result<(), PredecisionDomainValidationError> {
        let mut variable_keys = std::collections::BTreeSet::new();
        for variable in &self.variables {
            if variable.dimension_id.trim().is_empty()
                || variable.variable_id.trim().is_empty()
                || !variable_keys.insert((
                    variable.dimension_id.as_str(),
                    variable.variable_id.as_str(),
                ))
            {
                return Err(PredecisionDomainValidationError::DuplicateMember);
            }
            validate_unique_nonempty(variable.values.iter().map(String::as_str))?;
        }
        Ok(())
    }

    fn validate_constraint_incidence(&self) -> Result<(), PredecisionDomainValidationError> {
        let variable_positions = self
            .variables
            .iter()
            .enumerate()
            .map(|(index, variable)| {
                (
                    (
                        variable.dimension_id.as_str(),
                        variable.variable_id.as_str(),
                    ),
                    index,
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        for constraint in &self.hard_constraints {
            let mut previous = None;
            for variable in &constraint.variables {
                let position = variable_positions
                    .get(&(
                        variable.dimension_id.as_str(),
                        variable.variable_id.as_str(),
                    ))
                    .ok_or(PredecisionDomainValidationError::ConstraintIncidence)?;
                if previous.is_some_and(|prior| prior >= *position) {
                    return Err(PredecisionDomainValidationError::ConstraintIncidence);
                }
                previous = Some(*position);
            }
        }
        Ok(())
    }

    pub(super) fn computed_digest(
        &self,
    ) -> Result<super::PredecisionDomainDigest, PredecisionDomainValidationError> {
        digest(&(
            self.schema_version,
            &self.state,
            &self.selected_action,
            &self.manifest,
            &self.classification,
            &self.variables,
            &self.parameters,
            &self.hard_constraints,
            &self.disposition,
            self.retained_action_count,
        ))
    }

    pub(super) fn validate_authority_binding(
        &self,
    ) -> Result<(), PredecisionDomainValidationError> {
        let member_digest = Self::member_digest(
            &self.state,
            &self.selected_action,
            &self.manifest,
            &self.classification,
            &self.variables,
            &self.parameters,
            &self.hard_constraints,
            self.retained_action_count,
        )?;
        let mask_digest = digest(&(&self.variables, &self.parameters, &self.hard_constraints))?;
        let manifest_identity = self.manifest.identity_digest()?;
        let metadata_digest = digest(&manifest_identity)?;
        let manifest_scope = factored_scope(&self.manifest, &self.selected_action)?;
        let scope = match &self.disposition {
            PredecisionDomainDisposition::Certified { coverage } => coverage.scope().clone(),
            PredecisionDomainDisposition::Empty { .. }
            | PredecisionDomainDisposition::Unsupported { .. }
            | PredecisionDomainDisposition::Truncated { .. } => manifest_scope,
        };
        self.disposition.validate_coverage(
            &self.state,
            &scope,
            &member_digest,
            &mask_digest,
            &metadata_digest,
            self.retained_action_count,
        )
    }
}
