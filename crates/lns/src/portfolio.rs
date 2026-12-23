// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Validated operator declarations for the LNS portfolio seam.
//!
//! This module intentionally stops at the declaration boundary. It does not
//! select an operator, own policy state, or construct a proposal. The
//! declaration is the one readable source of member names and order that a
//! later engine binding can borrow.

use std::{collections::BTreeMap, marker::PhantomData};

use thiserror::Error;

use crate::search::Problem;

mod entry;
mod menu;
mod policy;
mod source;

pub use entry::{IdentityPolicyView, OperatorEntry, PolicyViewAdapter};
pub use menu::{
    DistinctPrivateBinding, OperatorCapability, OperatorMenu, OperatorSelectionError,
    OperatorSelectionRejection, OperatorSelectionRejectionEvidence, SelectedOperator,
};
pub use policy::{OperatorSelectionResult, PortfolioSelectionPolicy};
pub use source::{
    DirectProposalSource, OperatorPortfolio, PortfolioBuilderError, ProposalSource,
    ProposalSourceKind,
};

/// A readable name for one declared proposal operator.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct OperatorName(String);

impl OperatorName {
    /// Creates a name. Empty names are rejected when the portfolio is built.
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    /// Returns the name used in readable configuration and evidence.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for OperatorName {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl std::fmt::Display for OperatorName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Readable declaration data for one portfolio member.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperatorDescriptor {
    name: OperatorName,
}

impl OperatorDescriptor {
    /// Creates a descriptor from a readable operator name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: OperatorName::new(name),
        }
    }

    /// Returns the descriptor's readable name.
    pub const fn name(&self) -> &OperatorName {
        &self.name
    }
}

/// Why a portfolio declaration cannot be accepted.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum PortfolioDeclarationError {
    /// At least one member is required for a declared portfolio.
    #[error("operator portfolio must contain at least one operator")]
    Empty,
    /// A descriptor had no readable name.
    #[error("operator portfolio contains an empty operator name at declaration index {index}")]
    EmptyName {
        /// Position of the empty descriptor.
        index: usize,
    },
    /// Two descriptors used the same readable name.
    #[error(
        "operator portfolio contains duplicate operator name {name} at declaration indices {first} and {second}"
    )]
    DuplicateName {
        /// Repeated operator name.
        name: OperatorName,
        /// First declaration position using the name.
        first: usize,
        /// Later declaration position using the name.
        second: usize,
    },
    /// The evidence ordinal cannot represent this many declaration entries.
    #[error("operator portfolio contains {count} operators, exceeding the ordinal limit")]
    TooManyOperators {
        /// Number of descriptors supplied by the caller.
        count: usize,
    },
}

/// Engine/library-owned evidence projection for a declared operator.
///
/// This value is deliberately not constructible by callers. It identifies a
/// member's position within one already validated declaration; it is not a
/// proposal label, cross-run identity, or authority to execute an operator.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct OperatorOrdinal(u32);

impl OperatorOrdinal {
    /// Returns the zero-based declaration position used in evidence.
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Readable, engine-minted attribution for the operator selected in a transaction.
///
/// This is evidence only: it cannot authorize dispatch and has no public
/// constructor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SelectedOperatorEvidence {
    ordinal: OperatorOrdinal,
    operator: OperatorName,
    portfolio: Vec<OperatorName>,
    selection_rng: Option<deterministic_rng::RngEvidence>,
}

impl SelectedOperatorEvidence {
    pub(crate) const fn new(
        ordinal: OperatorOrdinal,
        operator: OperatorName,
        portfolio: Vec<OperatorName>,
        selection_rng: Option<deterministic_rng::RngEvidence>,
    ) -> Self {
        Self {
            ordinal,
            operator,
            portfolio,
            selection_rng,
        }
    }

    /// Declaration position of the selected operator.
    pub const fn ordinal(&self) -> OperatorOrdinal {
        self.ordinal
    }

    /// Readable selected operator name.
    pub const fn operator(&self) -> &OperatorName {
        &self.operator
    }

    /// Complete validated declaration in stable dispatch order.
    pub fn portfolio(&self) -> &[OperatorName] {
        &self.portfolio
    }

    /// Dedicated portfolio-selection stream after this selection.
    ///
    /// Singleton portfolios bypass policy arbitration and therefore retain
    /// `None` rather than inventing a stream or a zero draw.
    pub const fn selection_rng(&self) -> Option<&deterministic_rng::RngEvidence> {
        self.selection_rng.as_ref()
    }
}

/// One read-only declaration entry with its library-minted ordinal projection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeclaredOperator<'portfolio> {
    ordinal: OperatorOrdinal,
    descriptor: &'portfolio OperatorDescriptor,
}

impl<'portfolio> DeclaredOperator<'portfolio> {
    /// Returns the engine/library-owned evidence projection for this entry.
    pub const fn ordinal(self) -> OperatorOrdinal {
        self.ordinal
    }

    /// Returns the readable descriptor in declaration order.
    pub const fn descriptor(self) -> &'portfolio OperatorDescriptor {
        self.descriptor
    }
}

/// The validated, ordered operator declaration for one problem type.
///
/// The problem marker prevents accidentally reusing a declaration intended
/// for a different problem type. Operators are attached by a later engine
/// increment; this slice owns only names, order, and the ordinal projection.
pub struct DeclaredPortfolio<P: Problem> {
    operators: Vec<OperatorDescriptor>,
    problem: PhantomData<fn() -> P>,
}

impl<P: Problem> Clone for DeclaredPortfolio<P> {
    fn clone(&self) -> Self {
        Self {
            operators: self.operators.clone(),
            problem: PhantomData,
        }
    }
}

impl<P: Problem> std::fmt::Debug for DeclaredPortfolio<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeclaredPortfolio")
            .field("operators", &self.operators)
            .finish()
    }
}

impl<P: Problem> PartialEq for DeclaredPortfolio<P> {
    fn eq(&self, other: &Self) -> bool {
        self.operators == other.operators
    }
}

impl<P: Problem> Eq for DeclaredPortfolio<P> {}

impl<P: Problem> DeclaredPortfolio<P> {
    /// Validates and freezes one nonempty declaration in caller order.
    pub fn new(
        descriptors: impl IntoIterator<Item = OperatorDescriptor>,
    ) -> Result<Self, PortfolioDeclarationError> {
        let operators: Vec<_> = descriptors.into_iter().collect();
        if operators.is_empty() {
            return Err(PortfolioDeclarationError::Empty);
        }
        if u32::try_from(operators.len()).is_err() {
            return Err(PortfolioDeclarationError::TooManyOperators {
                count: operators.len(),
            });
        }

        {
            let mut first_index_by_name = BTreeMap::new();
            for (index, operator) in operators.iter().enumerate() {
                if operator.name.as_str().is_empty() {
                    return Err(PortfolioDeclarationError::EmptyName { index });
                }
                if let Some(&first) = first_index_by_name.get(operator.name.as_str()) {
                    return Err(PortfolioDeclarationError::DuplicateName {
                        name: operator.name.clone(),
                        first,
                        second: index,
                    });
                }
                first_index_by_name.insert(operator.name.as_str(), index);
            }
        }

        Ok(Self {
            operators,
            problem: PhantomData,
        })
    }

    /// Number of operators in declaration order.
    pub const fn len(&self) -> usize {
        self.operators.len()
    }

    /// Whether the declaration contains no operators.
    pub const fn is_empty(&self) -> bool {
        self.operators.is_empty()
    }

    /// Returns the descriptor at a declaration position.
    pub fn get(&self, index: usize) -> Option<&OperatorDescriptor> {
        self.operators.get(index)
    }

    /// Borrows every descriptor in authoritative declaration order.
    pub fn operators(&self) -> &[OperatorDescriptor] {
        &self.operators
    }

    /// Iterates declaration entries with library-minted ordinal projections.
    ///
    /// The ordinal is derived only after validation and cannot be supplied by
    /// a caller. It is suitable for readable evidence, but grants no operator
    /// execution authority.
    pub fn iter(&self) -> impl Iterator<Item = DeclaredOperator<'_>> {
        (0_u32..)
            .zip(self.operators.iter())
            .map(|(ordinal, descriptor)| DeclaredOperator {
                ordinal: OperatorOrdinal(ordinal),
                descriptor,
            })
    }
}

#[cfg(test)]
mod tests;
