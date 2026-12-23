// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Run compatibility admission for scored selection.

/// Closed runtime incompatibility categories checked before a transaction.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScorerRuntimeIncompatibility<Cause> {
    /// The checkpoint cannot be consumed by this scorer.
    Checkpoint(Cause),
    /// The declared family/schema is unsupported by this scorer.
    DeclaredFamilySchema(Cause),
    /// The selected inference backend is unavailable or incompatible.
    Backend(Cause),
    /// Device metadata is incompatible with the scorer artifact.
    DeviceMetadata(Cause),
}

/// Result of preflight, which starts no transaction when incompatible.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScorerPreflight<S, Cause> {
    /// The scorer may be invoked for a run.
    Ready(ReadyScorer<S>),
    /// The scorer cannot participate in this run.
    RuntimeIncompatible(ScorerRuntimeIncompatibility<Cause>),
}

/// A scorer capability minted only after successful preflight.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadyScorer<S>(S);

impl<S> ReadyScorer<S> {
    const fn new(scorer: S) -> Self {
        Self(scorer)
    }

    /// Borrows the admitted scorer.
    #[must_use]
    pub const fn get(&self) -> &S {
        &self.0
    }
}

impl<S, Cause> ScorerPreflight<S, Cause> {
    /// Mints a ready scorer capability after compatibility checks succeed.
    #[must_use]
    pub const fn ready(scorer: S) -> Self {
        Self::Ready(ReadyScorer::new(scorer))
    }

    /// Whether preflight admitted the scorer.
    #[must_use]
    pub const fn is_ready(&self) -> bool {
        matches!(self, Self::Ready(_))
    }

    /// Consumes preflight, returning the scorer only when it was admitted.
    pub fn into_ready(self) -> Result<ReadyScorer<S>, ScorerRuntimeIncompatibility<Cause>> {
        match self {
            Self::Ready(ready) => Ok(ready),
            Self::RuntimeIncompatible(cause) => Err(cause),
        }
    }
}
