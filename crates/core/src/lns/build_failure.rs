// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed failures for LNS repair-subproblem construction.

use std::fmt;

use std::sync::Arc;

use evidence_schema::{FailureCause, FailureClass, FailureKind};
use evidence_sink::{CapturedEvidence, SerializedDiagnostic};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::diagnostic_evidence::{self, DiagnosticEvidence};

/// The routing classes accepted by [`LnsRepairBuildFailure`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, evidence_schema::FailureClass)]
#[evidence(namespace = "constraint-solver.lns-repair-build-failure")]
pub enum LnsRepairBuildFailureKind {
    /// The selected neighborhood cannot be mapped to the domain model.
    InvalidNeighborhood,
    /// The domain-generated repair model is invalid.
    InvalidModel,
    /// The reference assignment needed for frozen context is invalid.
    InvalidReferenceAssignment,
    /// A domain validator rejected the scoped repair model.
    DomainValidation,
    /// The domain does not support this repair request.
    Unsupported,
    /// A build failure that does not fit a narrower category yet.
    Other,
}

impl LnsRepairBuildFailureKind {
    /// Stable human-facing label for this build-failure category.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::InvalidNeighborhood => "invalid-neighborhood",
            Self::InvalidModel => "invalid-model",
            Self::InvalidReferenceAssignment => "invalid-reference-assignment",
            Self::DomainValidation => "domain-validation",
            Self::Unsupported => "unsupported",
            Self::Other => "other",
        }
    }
}

/// Typed failure returned when a domain cannot build a repair subproblem.
///
/// The diagnostic is the sole authority for identity and evidence. Its class
/// is derived from the producer cause. Readers use
/// [`LnsRepairBuildFailureEvidence`] and cannot regain this producer capability.
///
/// ```compile_fail
/// use constraint_solver_core::LnsRepairBuildFailure;
/// let _: LnsRepairBuildFailure = serde_json::from_str("{}").unwrap();
/// ```
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct LnsRepairBuildFailure {
    #[serde(serialize_with = "diagnostic_evidence::serialize_shared")]
    diagnostic: Arc<SerializedDiagnostic>,
}

impl LnsRepairBuildFailure {
    /// Seals a complete typed cause into the producer transport.
    #[must_use]
    pub fn from_cause<C>(cause: C) -> Self
    where
        C: FailureCause + Serialize,
        C::Kind: FailureKind<Class = LnsRepairBuildFailureKind>,
    {
        Self {
            diagnostic: Arc::new(diagnostic_evidence::capture(&cause)),
        }
    }

    /// Converts producer authority to report facts with no inverse conversion.
    #[must_use]
    pub fn into_evidence(self) -> LnsRepairBuildFailureEvidence {
        LnsRepairBuildFailureEvidence {
            diagnostic: DiagnosticEvidence::Produced(self.diagnostic),
        }
    }

    /// The derived repair-build routing category.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "construction and decoding validate the diagnostic class"
    )]
    pub fn kind(&self) -> LnsRepairBuildFailureKind {
        <LnsRepairBuildFailureKind as FailureClass>::from_code(self.class())
            .expect("decoded diagnostic class was validated")
    }

    /// The complete diagnostic's stable code.
    #[must_use]
    pub fn code(&self) -> &str {
        self.diagnostic.code()
    }

    /// The complete diagnostic's validated class code.
    #[must_use]
    pub fn class(&self) -> &str {
        self.diagnostic.class()
    }

    /// The cause operands, or the explicit reason they could not be captured.
    #[must_use]
    pub fn evidence(&self) -> &CapturedEvidence {
        self.diagnostic.evidence()
    }
}

/// Decodable report evidence for a repair-subproblem construction failure.
///
/// This type is not accepted by the domain's repair-build producer interface.
///
/// ```compile_fail
/// use constraint_solver_core::{LnsRepairBuildFailure, LnsRepairBuildFailureEvidence};
/// fn forge(reader: LnsRepairBuildFailureEvidence) -> LnsRepairBuildFailure {
///     reader.into()
/// }
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LnsRepairBuildFailureEvidence {
    diagnostic: DiagnosticEvidence,
}

impl LnsRepairBuildFailureEvidence {
    /// The recorded build-failure routing category.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "both producer construction and report decoding validate this class"
    )]
    pub fn kind(&self) -> LnsRepairBuildFailureKind {
        <LnsRepairBuildFailureKind as FailureClass>::from_code(self.class())
            .expect("report diagnostic class was validated")
    }

    /// The complete diagnostic's stable code.
    #[must_use]
    pub fn code(&self) -> &str {
        self.diagnostic.code()
    }

    /// The complete diagnostic's validated class.
    #[must_use]
    pub fn class(&self) -> &str {
        self.diagnostic.class()
    }

    /// Whole captured cause operands or their explicit capture failure.
    #[must_use]
    pub fn evidence(&self) -> &CapturedEvidence {
        self.diagnostic.evidence()
    }
}

impl Serialize for LnsRepairBuildFailureEvidence {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.diagnostic.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for LnsRepairBuildFailureEvidence {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let decoded = DiagnosticEvidence::deserialize(deserializer)?;
        if <LnsRepairBuildFailureKind as FailureClass>::from_code(decoded.class()).is_none() {
            return Err(serde::de::Error::custom(format_args!(
                "unknown LNS repair-build failure class {:?}",
                decoded.class()
            )));
        }
        Ok(Self {
            diagnostic: decoded,
        })
    }
}

impl fmt::Display for LnsRepairBuildFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        diagnostic_evidence::display(self.code(), self.evidence(), f)
    }
}

impl std::error::Error for LnsRepairBuildFailure {}

impl fmt::Display for LnsRepairBuildFailureEvidence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        diagnostic_evidence::display(self.code(), self.evidence(), f)
    }
}
