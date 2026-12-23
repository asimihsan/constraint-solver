// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed failures for context and completion certification.

use thiserror::Error;

use super::super::certificate::CertificateValidationError;
use super::super::manifest::ExhaustivenessManifestValidationError;

/// Failures while validating the authority context.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum OracleContextError {
    /// A required portable identity is empty.
    #[error("oracle context identity `{field}` is empty")]
    EmptyIdentity {
        /// Identity field name.
        field: &'static str,
    },
    /// Manifest validation failed.
    #[error(transparent)]
    Manifest(#[from] ExhaustivenessManifestValidationError),
    /// Context serialization failed.
    #[error("failed to serialize oracle context: {message}")]
    Serialization {
        /// Serialization diagnostic.
        message: String,
    },
    /// Aggregate manifest cardinality overflowed.
    #[error("oracle context aggregate cardinality overflowed")]
    ArithmeticOverflow,
    /// Manifest scope could not be derived.
    #[error("manifest operator/dimension scope is invalid")]
    InvalidManifestScope,
}

/// Failures that prevent opaque completion construction.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum CompletionCertificationError {
    /// Raw evidence failed structural validation.
    #[error(transparent)]
    InvalidEvidence(#[from] CertificateValidationError),
    /// A variant-specific constructor received another evidence kind.
    #[error("completion evidence variant is not accepted by this constructor")]
    WrongEvidenceVariant,
    /// A child certificate was sealed for another state or deterministic context.
    #[error("completion certificate belongs to another validation context")]
    ContextMismatch,
    /// Evidence kind is inconsistent with manifest-derived coverage/classification.
    #[error("completion evidence does not match manifest-derived classification")]
    ClassificationMismatch,
    /// Finite outcome cardinality differs from the manifest dimension.
    #[error("finite outcome cardinality differs from manifest cardinality")]
    CardinalityMismatch,
    /// Sampled outcome strata differ from the manifest policy.
    #[error("sampled outcome strata differ from manifest policy")]
    StrataMismatch,
    /// Aggregate constituent keys, kinds, or completeness differ from the manifest.
    #[error("aggregate constituents do not exactly match the manifest")]
    ConstituentMismatch,
    /// Context identity could not be sealed.
    #[error(transparent)]
    InvalidContext(#[from] OracleContextError),
}
