// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Producer policy for unmeasured trials and its separate report evidence.

use std::sync::Arc;

use evidence_schema::FailureCause;
use evidence_sink::{CapturedEvidence, SerializedDiagnostic};
use serde::{Deserialize, Serialize};

use crate::lns::diagnostic_evidence::{self, DiagnosticEvidence};

#[cfg(test)]
#[path = "refusal_tests.rs"]
mod tests;

/// A fatal objective evaluator failure sealed from its complete typed cause.
///
/// This is producer authority. It is serializable but cannot be deserialized
/// or constructed from a decoded report diagnostic.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ObjectiveEvaluationFailure {
    #[serde(serialize_with = "diagnostic_evidence::serialize_shared")]
    diagnostic: Arc<SerializedDiagnostic>,
}

impl ObjectiveEvaluationFailure {
    /// Captures the entire cause, including an explicit serialization failure.
    #[must_use]
    pub fn from_cause<C: FailureCause + Serialize>(cause: C) -> Self {
        Self {
            diagnostic: Arc::new(diagnostic_evidence::capture(&cause)),
        }
    }

    /// The original cause's stable code.
    #[must_use]
    pub fn code(&self) -> &str {
        self.diagnostic.code()
    }

    /// The original cause's derived class.
    #[must_use]
    pub fn class(&self) -> &str {
        self.diagnostic.class()
    }

    /// Complete captured operands or their explicit capture failure.
    #[must_use]
    pub fn evidence(&self) -> &CapturedEvidence {
        self.diagnostic.evidence()
    }
}

impl std::fmt::Display for ObjectiveEvaluationFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        diagnostic_evidence::display(self.code(), self.evidence(), f)
    }
}

impl std::error::Error for ObjectiveEvaluationFailure {}

/// Producer declaration that an applied trial is outside its evaluation domain.
///
/// Only a complete serializable typed cause can mint this capability. Decoded
/// evidence has a different type and cannot be returned as a recoverable error.
///
/// ```compile_fail
/// use constraint_solver_core::DeclaredTrialRefusal;
/// let _: DeclaredTrialRefusal = serde_json::from_str("{}").unwrap();
/// ```
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct DeclaredTrialRefusal {
    failure: ObjectiveEvaluationFailure,
}

impl DeclaredTrialRefusal {
    /// Declares a recoverable trial refusal from its complete owning cause.
    ///
    /// # Errors
    ///
    /// Returns a fatal evaluation failure when the cause cannot be serialized.
    pub fn from_cause<C: FailureCause + Serialize>(
        cause: C,
    ) -> Result<Self, ObjectiveEvaluationFailure> {
        let failure = ObjectiveEvaluationFailure::from_cause(cause);
        if failure.evidence().operands().is_none() {
            return Err(failure);
        }
        Ok(Self { failure })
    }

    /// Moves producer evidence into the report/reader boundary exactly once.
    #[must_use]
    pub fn into_evidence(self) -> TrialRefusalEvidence {
        TrialRefusalEvidence {
            diagnostic: DiagnosticEvidence::Produced(self.failure.diagnostic),
        }
    }

    /// The original cause's stable code.
    #[must_use]
    pub fn code(&self) -> &str {
        self.failure.code()
    }

    /// The original cause's derived class.
    #[must_use]
    pub fn class(&self) -> &str {
        self.failure.class()
    }

    /// The complete cause operands.
    #[must_use]
    pub fn evidence(&self) -> &CapturedEvidence {
        self.failure.evidence()
    }
}

impl std::fmt::Display for DeclaredTrialRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.failure.fmt(f)
    }
}

impl std::error::Error for DeclaredTrialRefusal {}

/// Readable evidence that one applied trial was refused without a measurement.
///
/// Decoding preserves report facts without granting producer authority.
///
/// ```compile_fail
/// use constraint_solver_core::{DeclaredTrialRefusal, TrialRefusalEvidence};
/// fn forge(reader: TrialRefusalEvidence) -> DeclaredTrialRefusal {
///     reader.into()
/// }
/// ```
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct TrialRefusalEvidence {
    diagnostic: DiagnosticEvidence,
}

impl<'de> Deserialize<'de> for TrialRefusalEvidence {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let diagnostic = DiagnosticEvidence::deserialize(deserializer)?;
        if diagnostic.evidence().operands().is_none() {
            return Err(serde::de::Error::custom(
                "a recoverable trial refusal requires the complete captured cause",
            ));
        }
        Ok(Self { diagnostic })
    }
}

impl TrialRefusalEvidence {
    /// The recorded cause's stable code.
    #[must_use]
    pub fn code(&self) -> &str {
        self.diagnostic.code()
    }

    /// The recorded cause's class.
    #[must_use]
    pub fn class(&self) -> &str {
        self.diagnostic.class()
    }

    /// The complete recorded cause operands.
    #[must_use]
    pub fn evidence(&self) -> &CapturedEvidence {
        self.diagnostic.evidence()
    }
}

/// Closed measurement state shared by candidate storage and report readers.
///
/// Every field depending on a measurement belongs inside `Evaluated`'s payload.
/// Refusal cannot coexist with a measured score, snapshot, credit or acceptance.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrialMeasurement<M> {
    /// No evaluation was attempted, for example because the proposal was stale.
    NotEvaluated,
    /// The evaluator measured the applied candidate successfully.
    Evaluated(M),
    /// Evaluation was attempted but the domain declined to measure this trial.
    Refused(TrialRefusalEvidence),
}

impl<M> TrialMeasurement<M> {
    /// Measured state, absent for both unattempted and refused evaluations.
    #[must_use]
    pub const fn measured(&self) -> Option<&M> {
        match self {
            Self::Evaluated(measured) => Some(measured),
            Self::NotEvaluated | Self::Refused(_) => None,
        }
    }

    /// Mutable measured state without manufacturing a measurement for refusal.
    #[must_use]
    pub const fn measured_mut(&mut self) -> Option<&mut M> {
        match self {
            Self::Evaluated(measured) => Some(measured),
            Self::NotEvaluated | Self::Refused(_) => None,
        }
    }

    /// Original unmeasured refusal, absent for evaluated and unattempted states.
    #[must_use]
    pub const fn refusal(&self) -> Option<&TrialRefusalEvidence> {
        match self {
            Self::Refused(refusal) => Some(refusal),
            Self::NotEvaluated | Self::Evaluated(_) => None,
        }
    }
}
