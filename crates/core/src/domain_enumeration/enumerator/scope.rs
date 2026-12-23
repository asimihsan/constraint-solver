// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Manifest-derived key for one enumeration constituent.

use serde::{Deserialize, Serialize};

use super::FiniteEnumerationFailure;

/// Exact manifest operator/dimension key for one constituent producer token.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct DomainScope {
    operator_id: String,
    dimension_id: String,
}

impl DomainScope {
    /// Creates a non-empty operator/dimension key.
    pub fn new(
        operator_id_input: impl Into<String>,
        dimension_id_input: impl Into<String>,
    ) -> Result<Self, FiniteEnumerationFailure> {
        let operator_id = operator_id_input.into();
        let dimension_id = dimension_id_input.into();
        if operator_id.trim().is_empty() || dimension_id.trim().is_empty() {
            return Err(FiniteEnumerationFailure::InvalidScope);
        }
        Ok(Self {
            operator_id,
            dimension_id,
        })
    }

    /// Returns the operator identity.
    #[must_use]
    pub fn operator_id(&self) -> &str {
        &self.operator_id
    }

    /// Returns the dimension identity.
    #[must_use]
    pub fn dimension_id(&self) -> &str {
        &self.dimension_id
    }
}
