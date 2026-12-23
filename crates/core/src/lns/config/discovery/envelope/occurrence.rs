// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Read-only resolved configuration occurrences.

use serde::{Deserialize, Serialize};

use super::super::{
    LnsConfigApplicability, LnsConfigPath, LnsConfigRuntimeResolution, LnsConfigValue,
};

/// One occurrence projected from a validated canonical configuration.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ResolvedLnsConfigOccurrence {
    path: LnsConfigPath,
    configured_value: LnsConfigValue,
    differs_from_default: bool,
    non_default_configured_value: Option<LnsConfigValue>,
    applicability: LnsConfigApplicability,
    runtime_resolution: LnsConfigRuntimeResolution,
}

impl ResolvedLnsConfigOccurrence {
    pub(crate) fn new(
        path: LnsConfigPath,
        configured_value: LnsConfigValue,
        differs_from_default: bool,
        applicability: LnsConfigApplicability,
        runtime_resolution: LnsConfigRuntimeResolution,
    ) -> Self {
        let non_default_configured_value = differs_from_default.then(|| configured_value.clone());
        Self {
            path,
            configured_value,
            differs_from_default,
            non_default_configured_value,
            applicability,
            runtime_resolution,
        }
    }

    /// Returns the exact typed occurrence path.
    #[must_use]
    pub const fn path(&self) -> &LnsConfigPath {
        &self.path
    }

    /// Returns the value present in the validated source configuration.
    #[must_use]
    pub const fn configured_value(&self) -> &LnsConfigValue {
        &self.configured_value
    }

    /// Returns whether the configured value differs from its documented default.
    #[must_use]
    pub const fn differs_from_default(&self) -> bool {
        self.differs_from_default
    }

    /// Returns the configured value only when it differs from the documented default.
    #[must_use]
    pub const fn non_default_configured_value(&self) -> Option<&LnsConfigValue> {
        self.non_default_configured_value.as_ref()
    }

    /// Returns whether this occurrence contributes active behavior.
    #[must_use]
    pub const fn applicability(&self) -> LnsConfigApplicability {
        self.applicability
    }

    /// Returns the config-resolved value or exact runtime context still required.
    #[must_use]
    pub const fn runtime_resolution(&self) -> &LnsConfigRuntimeResolution {
        &self.runtime_resolution
    }

    pub(crate) fn set_runtime_resolution(&mut self, resolution: LnsConfigRuntimeResolution) {
        self.runtime_resolution = resolution;
    }

    pub(crate) fn prefix_path(&mut self, prefix: &LnsConfigPath) {
        self.path = self.path.with_prefix(prefix);
    }
}
