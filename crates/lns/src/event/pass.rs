// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Distinct charged-pass projections.

use super::{AttemptedCandidateEvidence, FinalValidationFailure, IterationOrdinal, PassCause};
use crate::search::Problem;

/// Evidence for a charged pass before candidate facts are materialized.
pub struct PreMaterializationPass<P: Problem> {
    /// Charged iteration occurrence.
    pub iteration: IterationOrdinal,
    /// Attempt evidence when selection advanced that far.
    pub attempted: Option<AttemptedCandidateEvidence<P>>,
    /// Typed transient cause.
    pub cause: PassCause,
}

impl<P: Problem> Clone for PreMaterializationPass<P> {
    fn clone(&self) -> Self {
        Self {
            iteration: self.iteration,
            attempted: self.attempted.clone(),
            cause: self.cause,
        }
    }
}

impl<P: Problem> PartialEq for PreMaterializationPass<P> {
    fn eq(&self, other: &Self) -> bool {
        self.iteration == other.iteration
            && self.attempted == other.attempted
            && self.cause == other.cause
    }
}

impl<P: Problem> Eq for PreMaterializationPass<P> {}

/// Evidence for a charged pass after a candidate state was materialized.
pub struct MaterializedPass<P: Problem> {
    /// Charged iteration occurrence.
    pub iteration: IterationOrdinal,
    /// Typed transient cause.
    pub cause: PassCause,
    /// Candidate evidence when final validation rejected the state.
    pub final_validation_failure: Option<FinalValidationFailure<P>>,
}

impl<P: Problem> Clone for MaterializedPass<P> {
    fn clone(&self) -> Self {
        Self {
            iteration: self.iteration,
            cause: self.cause,
            final_validation_failure: self.final_validation_failure.clone(),
        }
    }
}

impl<P: Problem> PartialEq for MaterializedPass<P> {
    fn eq(&self, other: &Self) -> bool {
        self.iteration == other.iteration
            && self.cause == other.cause
            && self.final_validation_failure == other.final_validation_failure
    }
}

impl<P: Problem> Eq for MaterializedPass<P> {}

/// Evidence for a charged pass, with distinct pre- and post-materialization
/// shapes so attempted facts cannot be retained twice.
pub enum PassedTransaction<P: Problem> {
    /// The proposal stopped before the engine owned a materialized state.
    PreMaterialization(PreMaterializationPass<P>),
    /// The engine materialized exactly one state occurrence.
    Materialized(MaterializedPass<P>),
}

impl<P: Problem> PassedTransaction<P> {
    /// Charged iteration occurrence.
    pub const fn iteration(&self) -> IterationOrdinal {
        match self {
            Self::PreMaterialization(pass) => pass.iteration,
            Self::Materialized(pass) => pass.iteration,
        }
    }

    /// Typed transient cause.
    pub const fn cause(&self) -> PassCause {
        match self {
            Self::PreMaterialization(pass) => pass.cause,
            Self::Materialized(pass) => pass.cause,
        }
    }

    /// Attempt evidence retained only for a pre-materialization pass.
    pub const fn attempted(&self) -> Option<&AttemptedCandidateEvidence<P>> {
        match self {
            Self::PreMaterialization(pass) => pass.attempted.as_ref(),
            Self::Materialized(_) => None,
        }
    }

    /// Final-validation evidence retained only for a materialized pass.
    pub const fn final_validation_failure(&self) -> Option<&FinalValidationFailure<P>> {
        match self {
            Self::PreMaterialization(_) => None,
            Self::Materialized(pass) => pass.final_validation_failure.as_ref(),
        }
    }
}

impl<P: Problem> Clone for PassedTransaction<P> {
    fn clone(&self) -> Self {
        match self {
            Self::PreMaterialization(pass) => Self::PreMaterialization(pass.clone()),
            Self::Materialized(pass) => Self::Materialized(pass.clone()),
        }
    }
}

impl<P: Problem> PartialEq for PassedTransaction<P> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::PreMaterialization(left), Self::PreMaterialization(right)) => left == right,
            (Self::Materialized(left), Self::Materialized(right)) => left == right,
            _ => false,
        }
    }
}

impl<P: Problem> Eq for PassedTransaction<P> {}
