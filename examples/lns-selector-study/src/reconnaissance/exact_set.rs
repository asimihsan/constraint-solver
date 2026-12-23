// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Fallible exact-set construction and canonical repair ordering.

use constraint_solver_lns::{
    DestroySize, DeterministicRng, EvaluatedState, LegalVariables, Problem, SelectFreed, VariableId,
};

/// A proposed exact set paired with its authoritative legal-domain ordering.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExactDestroySet {
    proposed: Vec<u32>,
    canonical: Vec<u32>,
    label: String,
}

/// Why proposed membership cannot form the declared exact set.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ExactSetError {
    /// Proposed cardinality differs from the frozen `k`.
    #[error("exact destroy set has {actual} members; expected {expected}")]
    WrongCardinality {
        /// Frozen exact cardinality.
        expected: usize,
        /// Submitted cardinality.
        actual: usize,
    },
    /// The proposal repeats one member.
    #[error("exact destroy set repeats variable {variable}")]
    Duplicate {
        /// Repeated dense variable identifier.
        variable: u32,
    },
    /// The proposal names a member outside the legal domain.
    #[error("exact destroy set names illegal variable {variable}")]
    Illegal {
        /// Illegal dense variable identifier.
        variable: u32,
    },
}

impl ExactDestroySet {
    /// Validates exact membership and canonicalizes it in `legal_domain` order.
    pub fn try_new(
        proposed: Vec<u32>,
        legal_domain: &[u32],
        exact_k: usize,
    ) -> Result<Self, ExactSetError> {
        if proposed.len() != exact_k {
            return Err(ExactSetError::WrongCardinality {
                expected: exact_k,
                actual: proposed.len(),
            });
        }
        for (position, variable) in proposed.iter().copied().enumerate() {
            if proposed[..position].contains(&variable) {
                return Err(ExactSetError::Duplicate { variable });
            }
            if !legal_domain.contains(&variable) {
                return Err(ExactSetError::Illegal { variable });
            }
        }
        let canonical: Vec<u32> = legal_domain
            .iter()
            .copied()
            .filter(|variable| proposed.contains(variable))
            .collect();
        let label = canonical_label(&canonical);
        Ok(Self {
            proposed,
            canonical,
            label,
        })
    }

    /// Original selector-proposed order, retained only as auxiliary evidence.
    #[must_use]
    pub fn proposed(&self) -> &[u32] {
        &self.proposed
    }

    /// Legal-domain order used by repair.
    #[must_use]
    pub fn canonical(&self) -> &[u32] {
        &self.canonical
    }

    /// Membership label derived only from canonical legal-domain order.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
}

pub(super) fn canonical_label(canonical: &[u32]) -> String {
    canonical
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

impl<P: Problem> SelectFreed<P> for ExactDestroySet {
    type Workspace = ();

    fn select(
        &self,
        _problem: &P,
        _current: &EvaluatedState<P>,
        _legal: LegalVariables<'_>,
        _destroy: DestroySize,
        _rng: &mut DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        selected.extend(self.canonical.iter().copied().map(VariableId));
    }
}
