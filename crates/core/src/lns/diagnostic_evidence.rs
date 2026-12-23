// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! One-way transport from sealed producer diagnostics to decoded report facts.

use std::sync::Arc;

use evidence_schema::FailureCause;
use evidence_sink::{CapturedEvidence, DecodedDiagnostic, Diagnostic, SerializedDiagnostic};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[cfg(test)]
#[path = "diagnostic_evidence_tests.rs"]
mod tests;

// Reports share each sealed diagnostic across candidate and event clones.
#[derive(Clone, Debug)]
pub(super) enum DiagnosticEvidence {
    Produced(Arc<SerializedDiagnostic>),
    Decoded(Arc<DecodedDiagnostic>),
}

impl DiagnosticEvidence {
    pub(super) fn code(&self) -> &str {
        match self {
            Self::Produced(value) => value.code(),
            Self::Decoded(value) => value.code(),
        }
    }

    pub(super) fn class(&self) -> &str {
        match self {
            Self::Produced(value) => value.class(),
            Self::Decoded(value) => value.class(),
        }
    }

    fn subject(&self) -> &serde_json::Value {
        match self {
            Self::Produced(value) => value.subject(),
            Self::Decoded(value) => value.subject(),
        }
    }

    pub(super) fn evidence(&self) -> &CapturedEvidence {
        match self {
            Self::Produced(value) => value.evidence(),
            Self::Decoded(value) => value.evidence(),
        }
    }
}

impl PartialEq for DiagnosticEvidence {
    fn eq(&self, other: &Self) -> bool {
        self.code() == other.code()
            && self.class() == other.class()
            && self.subject() == other.subject()
            && self.evidence() == other.evidence()
    }
}

impl Eq for DiagnosticEvidence {}

impl Serialize for DiagnosticEvidence {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Produced(value) => value.as_ref().serialize(serializer),
            Self::Decoded(value) => value.as_ref().serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for DiagnosticEvidence {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        DecodedDiagnostic::deserialize(deserializer)
            .map(Arc::new)
            .map(Self::Decoded)
    }
}

#[expect(
    clippy::expect_used,
    reason = "the fixed unit subject is infallibly serializable; failed cause capture remains typed evidence"
)]
pub(super) fn capture<C: FailureCause + Serialize>(cause: &C) -> SerializedDiagnostic {
    SerializedDiagnostic::from_diagnostic(&Diagnostic::of((), cause))
        .expect("unit diagnostic subject is always serializable")
}

pub(super) fn display(
    code: &str,
    evidence: &CapturedEvidence,
    formatter: &mut std::fmt::Formatter<'_>,
) -> std::fmt::Result {
    match evidence {
        CapturedEvidence::Captured(_) => write!(formatter, "{code} (captured)"),
        CapturedEvidence::Uncapturable(failure) => write!(formatter, "{code} ({failure})"),
    }
}

pub(super) fn serialize_shared<S: Serializer>(
    diagnostic: &Arc<SerializedDiagnostic>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    diagnostic.as_ref().serialize(serializer)
}
