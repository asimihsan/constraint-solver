// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Validation errors shared by sealed predecision domains.

use thiserror::Error;

use super::{PredecisionAuthorityValidationError, PredecisionStateRefValidationError};
use crate::{ExhaustivenessManifestValidationError, LnsOperatorActionValidationError};

/// Invalid predecision domain envelope.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum PredecisionDomainValidationError {
    /// Unsupported schema.
    #[error("unsupported predecision domain schema {actual}")]
    UnsupportedSchema {
        /// Supplied schema version.
        actual: u32,
    },
    /// State identity failed validation.
    #[error(transparent)]
    State(#[from] PredecisionStateRefValidationError),
    /// Completion evidence is not bound to this exact domain payload.
    #[error(transparent)]
    Authority(#[from] PredecisionAuthorityValidationError),
    /// Existing manifest failed validation.
    #[error(transparent)]
    Manifest(#[from] ExhaustivenessManifestValidationError),
    /// Required identity is blank.
    #[error("predecision domain identity must not be empty")]
    EmptyIdentity,
    /// Canonical ordinal sequence is not gap-free.
    #[error("predecision domain members are not in canonical ordinal order")]
    NonCanonicalOrder,
    /// Stable member identity appears more than once.
    #[error("predecision domain contains a duplicate member")]
    DuplicateMember,
    /// Disposition accounting disagrees with retained members.
    #[error("predecision domain count accounting is inconsistent")]
    CountMismatch,
    /// Manifest classification was caller-asserted incorrectly.
    #[error("predecision manifest classification does not match validation")]
    ManifestClassificationMismatch,
    /// Canonical digest differs from the envelope.
    #[error("predecision domain digest does not match canonical payload")]
    DigestMismatch,
    /// A selected action does not match the provider request key.
    #[error("predecision neighborhood request key does not match state/action/coordinate")]
    RequestKeyMismatch,
    /// Selected action identity is malformed.
    #[error(transparent)]
    InvalidAction(#[from] LnsOperatorActionValidationError),
    /// Selected action is not registered by the bound manifest.
    #[error("predecision selected action is absent from the bound manifest")]
    ActionNotInManifest,
    /// A hard constraint references an unknown or reordered variable.
    #[error("predecision hard-constraint variable incidence is invalid")]
    ConstraintIncidence,
    /// Certified factored metadata is not derivable from proof-model authority.
    #[error("predecision factored model is not authenticated by the certified manifest")]
    FactoredModelAuthorityMismatch,
    /// Canonical serialization failed.
    #[error("failed to serialize predecision domain: {message}")]
    Serialization {
        /// Serialization diagnostic.
        message: String,
    },
}

/// Failure while an oracle certifies and seals a typed predecision domain.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum PredecisionCertificationError {
    /// Oracle evidence or context failed typed certification.
    #[error(transparent)]
    Oracle(#[from] crate::CompletionCertificationError),
    /// The typed domain failed its canonical validation.
    #[error(transparent)]
    Domain(#[from] PredecisionDomainValidationError),
    /// A sealed coverage binding was inconsistent with the exact payload.
    #[error(transparent)]
    Authority(#[from] PredecisionAuthorityValidationError),
    /// Run-start envelope validation failed.
    #[error(transparent)]
    RunStart(Box<super::PredecisionRunStartValidationError>),
    /// Canonical row serialization failed.
    #[error("failed to serialize predecision certification rows: {message}")]
    Serialization {
        /// Serialization diagnostic.
        message: String,
    },
}

impl From<serde_json::Error> for PredecisionCertificationError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialization {
            message: error.to_string(),
        }
    }
}

impl From<super::PredecisionRunStartValidationError> for PredecisionCertificationError {
    fn from(error: super::PredecisionRunStartValidationError) -> Self {
        Self::RunStart(Box::new(error))
    }
}
