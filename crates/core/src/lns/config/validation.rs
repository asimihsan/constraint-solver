// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Validation, canonical identity, and resolved evidence for LNS configuration.

use std::collections::BTreeSet;

use crate::sha256::hex_digest;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{LnsOperatorId, LnsOperatorSelector, LnsOptions, SelectorId};

use super::{
    LnsSearchConfig,
    evidence::{ResolvedLnsSearchConfigEvidence, resolved_evidence},
    rules,
};

/// Deterministic truncation or compatibility warning from config validation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsConfigWarning {
    /// A checkpoint truncates the full deterministic scheduling horizon.
    DeterministicCheckpointTruncation {
        /// Completed iteration prefix returned.
        checkpoint_iterations: u64,
        /// Full scheduling horizon retained for policy decisions.
        max_iterations: u64,
    },
}

/// Validated type-state configuration with stable canonical identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedLnsSearchConfig {
    config: LnsSearchConfig,
    canonical_json: Vec<u8>,
    sha256_hex: String,
    warnings: Vec<LnsConfigWarning>,
}

impl ValidatedLnsSearchConfig {
    /// Returns the validated canonical POD.
    #[must_use]
    pub const fn config(&self) -> &LnsSearchConfig {
        &self.config
    }

    /// Returns stable canonical JSON bytes.
    #[must_use]
    pub fn canonical_json(&self) -> Vec<u8> {
        self.canonical_json.clone()
    }

    /// Returns lowercase SHA-256 identity for the canonical bytes.
    #[must_use]
    pub fn sha256_hex(&self) -> String {
        self.sha256_hex.clone()
    }

    /// Returns typed warnings observed during validation.
    #[must_use]
    pub fn warnings(&self) -> &[LnsConfigWarning] {
        &self.warnings
    }

    /// Resolves into legacy orchestration options after validation.
    pub fn into_lns_options(self) -> Result<LnsOptions, LnsSearchConfigError> {
        self.config.legacy_options()
    }

    /// Projects effective values and exact work semantics for evidence.
    pub fn resolved_evidence(
        &self,
    ) -> Result<ResolvedLnsSearchConfigEvidence, LnsSearchConfigError> {
        resolved_evidence(&self.config, &self.sha256_hex, &self.warnings)
    }

    /// Projects the exact active occurrences in this validated configuration.
    pub fn resolved_discovery(
        &self,
    ) -> Result<super::ResolvedLnsConfigDiscovery, super::LnsConfigDiscoveryError> {
        super::discovery::resolved(&self.config, &self.sha256_hex)
    }

    /// Constructs a runtime selector whose policy and debug mode are exactly
    /// the values covered by this validated config's canonical digest.
    ///
    /// Callers add typed action slots to the returned empty selector. This is
    /// the binding from serialized selection policy to runtime.
    #[must_use]
    pub fn operator_selector<P>(&self, id: impl Into<SelectorId>) -> LnsOperatorSelector<P> {
        LnsOperatorSelector::new(id, self.config.neighborhood.operator_selection.clone())
            .with_debug_mode(self.config.neighborhood.debug_mode)
    }

    /// Validates a caller-owned domain-evidence reference against this config's
    /// inclusive per-visit evidence maxima.
    pub fn validate_domain_evidence_ref(
        &self,
        reference: &crate::DomainEvidenceRef,
    ) -> Result<crate::ValidatedDomainEvidenceRef, crate::DomainEvidenceRefValidationError> {
        reference.validate(&self.config.evidence)
    }
}

impl LnsConfigWarning {
    /// Returns the stable discoverable constraint that produced this warning.
    #[must_use]
    pub fn constraint_id(&self) -> super::LnsConfigConstraintId {
        rules::warning_constraint_id(self)
    }
}

/// Invalid canonical LNS configuration.
///
/// Per-class Dirichlet prior bounds belong to the checked
/// [`crate::DirichletClassPriors`] value. Unchecked priors cannot enter a
/// configuration, so root validation has no second prior-cap error.
///
/// ```compile_fail,E0451
/// use constraint_solver_core::{DirichletClassPriors, DIRICHLET_TS_CLASS_COUNT};
/// let unchecked = DirichletClassPriors {
///     milli_counts: [u64::MAX; DIRICHLET_TS_CLASS_COUNT],
/// };
/// ```
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum LnsSearchConfigError {
    /// Unsupported serialized configuration schema.
    #[error("unsupported LNS search config version {actual}; expected {expected}")]
    UnsupportedVersion {
        /// Version implemented by this build.
        expected: u32,
        /// Version supplied by the caller.
        actual: u32,
    },
    /// An enabled role has an empty stable ID.
    #[error("enabled {role} operator ID must not be empty")]
    EmptyOperatorId {
        /// Role whose entry was invalid.
        role: &'static str,
    },
    /// A role schedule repeats one stable ID.
    #[error("duplicate {role} operator ID {operator_id}")]
    DuplicateOperatorId {
        /// Role whose schedule was invalid.
        role: &'static str,
        /// Repeated stable ID.
        operator_id: LnsOperatorId,
    },
    /// An enabled role declared a zero retained-output maximum.
    #[error("enabled {role} operator {operator_id} has zero retained-output maximum")]
    ZeroOutputMaximum {
        /// Role whose entry was invalid.
        role: &'static str,
        /// Invalid stable ID.
        operator_id: LnsOperatorId,
    },
    /// Draft attempts cannot cover the declared retained maximum.
    #[error(
        "{role} operator {operator_id} draft-attempt maximum {attempts} is below retained maximum {outputs}"
    )]
    InsufficientDraftAttempts {
        /// Role whose entry was invalid.
        role: &'static str,
        /// Invalid stable ID.
        operator_id: LnsOperatorId,
        /// Declared attempt maximum.
        attempts: u64,
        /// Declared retained maximum.
        outputs: u64,
    },
    /// Checked composed refinement multiplicity overflowed `u64`.
    #[error("proposal-refinement multiplicity overflow at operator {operator_id}")]
    RefinementMultiplicityOverflow {
        /// Entry whose multiplication overflowed.
        operator_id: LnsOperatorId,
    },
    /// Archive restart was requested while complete-state storage was disabled.
    #[error("archive restart requires nonzero archive capacity")]
    RestartWithoutArchive,
    /// Preview duration must be nonzero.
    #[error("preview wall-clock maximum must be nonzero")]
    ZeroPreviewDuration,
    /// A target score was not model-feasible.
    #[error("termination target score must be model-feasible")]
    InvalidTargetScore,
    /// A required positive generic policy count was zero.
    #[error("LNS config field {field} must be nonzero")]
    ZeroPolicyCount {
        /// Stable canonical field name.
        field: &'static str,
    },
    /// A configured runtime count exceeded the native/wasm32 range.
    #[error("LNS config field {field} value {actual} exceeds common maximum {maximum}")]
    PlatformCountOutOfRange {
        /// Stable canonical field name.
        field: &'static str,
        /// Configured value on this platform.
        actual: u64,
        /// Maximum representable on every supported target.
        maximum: u64,
    },
    /// Late acceptance requires a nonempty history.
    #[error("late acceptance history length must be nonzero")]
    ZeroLateAcceptanceHistory,
    /// A per-mille probability or weight exceeded its legal range.
    #[error("LNS config field {field} value {value} exceeds 1000 per-mille")]
    InvalidPerMille {
        /// Stable canonical field name.
        field: &'static str,
        /// Invalid configured value.
        value: u16,
    },
    /// Adaptive minimum weight exceeded its initial weight.
    #[error("segmented-roulette minimum weight exceeds initial weight")]
    MinimumWeightExceedsInitial,
    /// UCB exploration coefficient exceeded its inclusive maximum.
    #[error("LNS config field ucb.coefficient-ppm value {value} exceeds maximum {maximum}")]
    UcbCoefficientOutOfRange {
        /// Invalid configured value.
        value: u64,
        /// Inclusive maximum.
        maximum: u64,
    },
    /// UCB forced-exploration pull threshold exceeded its inclusive maximum.
    #[error("LNS config field ucb.cold-start-min-pulls value {value} exceeds maximum {maximum}")]
    UcbColdStartMinPullsOutOfRange {
        /// Invalid configured value.
        value: u64,
        /// Inclusive maximum.
        maximum: u64,
    },
    /// UCB decay half-life exceeded its inclusive maximum.
    #[error(
        "LNS config field ucb.decay-half-life-decisions value {value} exceeds maximum {maximum}"
    )]
    UcbDecayHalfLifeOutOfRange {
        /// Invalid configured value.
        value: u64,
        /// Inclusive maximum.
        maximum: u64,
    },
    /// UCB total epsilon exploration floor exceeded its inclusive maximum.
    #[error("LNS config field ucb.epsilon-floor-per-mille value {value} exceeds maximum {maximum}")]
    UcbEpsilonFloorOutOfRange {
        /// Invalid configured value.
        value: u64,
        /// Inclusive maximum.
        maximum: u64,
    },
    /// `dirichlet-ts` forced cold-start pull threshold exceeded its maximum.
    #[error(
        "LNS config field dirichlet-ts.cold-start-min-pulls value {value} exceeds maximum {maximum}"
    )]
    DirichletTsColdStartMinPullsOutOfRange {
        /// Invalid configured value.
        value: u64,
        /// Inclusive maximum.
        maximum: u64,
    },
    /// `dirichlet-ts` decay half-life exceeded its inclusive maximum.
    #[error(
        "LNS config field dirichlet-ts.decay-half-life-decisions value {value} exceeds maximum {maximum}"
    )]
    DirichletTsDecayHalfLifeOutOfRange {
        /// Invalid configured value.
        value: u64,
        /// Inclusive maximum.
        maximum: u64,
    },
    /// Canonical serialization unexpectedly failed.
    #[error("canonical LNS config serialization failed: {message}")]
    CanonicalSerialization {
        /// Serialization diagnostic.
        message: String,
    },
    /// Wall-clock preview configuration cannot enter deterministic orchestration.
    #[error("wall-clock LNS limits are preview/CLI-only and cannot run as deterministic search")]
    PreviewOnlyLimit,
}

impl LnsSearchConfigError {
    /// Returns the stable discoverable constraint violated by invalid input.
    ///
    /// Internal serialization failures and attempts to run a preview-only
    /// limit are not authoring-constraint violations and therefore return
    /// `None`.
    #[must_use]
    pub fn constraint_id(&self) -> Option<super::LnsConfigConstraintId> {
        rules::error_constraint_id(self)
    }
}

pub(super) fn canonical_json(config: &LnsSearchConfig) -> Result<Vec<u8>, LnsSearchConfigError> {
    serde_json::to_vec(config).map_err(|error| LnsSearchConfigError::CanonicalSerialization {
        message: error.to_string(),
    })
}

pub(super) fn validate(
    config: LnsSearchConfig,
) -> Result<ValidatedLnsSearchConfig, LnsSearchConfigError> {
    let warnings = rules::validate(&config)?;
    let canonical_json = canonical_json(&config)?;
    let sha256_hex = hex_digest(&canonical_json);
    Ok(ValidatedLnsSearchConfig {
        config,
        canonical_json,
        sha256_hex,
        warnings,
    })
}

pub(super) fn validate_refinement_schedule(
    schedule: &super::ProposalRefinementScheduleConfig,
) -> Result<(), LnsSearchConfigError> {
    let mut ids = BTreeSet::new();
    let mut composed = 1_u64;
    for entry in &schedule.entries {
        rules::validate_entry(
            "proposal-refinement",
            &entry.operator_id,
            entry.enabled,
            entry.max_outputs_per_input,
            entry.max_draft_attempts_per_invocation,
            &mut ids,
        )?;
        if entry.enabled {
            composed = composed
                .checked_mul(entry.max_outputs_per_input)
                .ok_or_else(|| LnsSearchConfigError::RefinementMultiplicityOverflow {
                    operator_id: entry.operator_id.clone(),
                })?;
        }
    }
    Ok(())
}
