// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Transaction-bound operator capabilities.
//!
//! An [`OperatorMenu`] is created by the engine for one proposal transaction.
//! It is intentionally not constructible by callers. A policy consumes one
//! capability through [`OperatorMenu::select`]; it never returns an index,
//! name, or ordinal as proposal authority.

use std::{fmt, ptr};

use thiserror::Error;

use super::{DeclaredPortfolio, OperatorDescriptor, OperatorOrdinal, SelectedOperatorEvidence};
use crate::{
    event::{RunOrdinal, TransactionOrdinal},
    search::Problem,
};

#[cfg(test)]
pub(super) mod test_support;

/// Private non-zero witness owned by one proposal transaction.
pub(super) struct TransactionScopeToken {
    _private: u8,
}

impl TransactionScopeToken {
    pub(super) const fn new() -> Self {
        Self { _private: 0 }
    }
}

/// Private non-zero witness for one sealed legal menu.
pub(super) struct MenuScopeToken {
    _private: u8,
}

impl MenuScopeToken {
    pub(super) const fn new() -> Self {
        Self { _private: 0 }
    }
}

/// A sealed menu of operators bound to one run and transaction.
pub struct OperatorMenu<'portfolio, 'transaction, P: Problem> {
    run: *const (),
    run_ordinal: RunOrdinal,
    portfolio: &'portfolio DeclaredPortfolio<P>,
    menu: *const (),
    transaction: TransactionOrdinal,
    next: u32,
    transaction_scope: &'transaction TransactionScopeToken,
}

impl<P: Problem> fmt::Debug for OperatorMenu<'_, '_, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OperatorMenu")
            .field("operator_count", &self.portfolio.len())
            .field("transaction", &self.transaction)
            .finish_non_exhaustive()
    }
}

impl<'portfolio, 'transaction, P: Problem> OperatorMenu<'portfolio, 'transaction, P> {
    /// Creates an engine-bound menu. The constructor is crate-private because
    /// only the engine can establish the run/menu/transaction witnesses.
    pub(super) fn bind(
        run: *const (),
        run_ordinal: RunOrdinal,
        portfolio: &'portfolio DeclaredPortfolio<P>,
        menu_scope: &MenuScopeToken,
        transaction_scope: &'transaction TransactionScopeToken,
        transaction: TransactionOrdinal,
    ) -> Self {
        Self {
            run,
            run_ordinal,
            portfolio,
            menu: ptr::from_ref(menu_scope).cast(),
            transaction,
            next: 0,
            transaction_scope,
        }
    }

    /// Returns the next library-minted capability in declaration order.
    ///
    /// The capability is a consuming authority. Its ordinal is available on
    /// the capability only as readable evidence; it cannot be supplied to
    /// [`Self::select`] in place of the capability.
    pub fn next_capability(&mut self) -> Option<OperatorCapability<'portfolio, 'transaction, P>> {
        let ordinal = OperatorOrdinal(self.next);
        let index = usize::try_from(self.next).ok()?;
        let descriptor = self.portfolio.get(index)?;
        self.next = self.next.checked_add(1)?;
        Some(OperatorCapability {
            run: self.run,
            run_ordinal: self.run_ordinal,
            portfolio: self.portfolio,
            menu: self.menu,
            transaction: self.transaction,
            ordinal,
            index,
            descriptor,
            transaction_scope: self.transaction_scope,
        })
    }

    /// Consumes the menu and one capability as the selected operator.
    ///
    /// `ArbitrationUsed` remains a named, typed work value. The later engine
    /// slice will compose it with the delegated member's selection work; this
    /// boundary deliberately does not scalarize or otherwise interpret it.
    pub fn select<ArbitrationUsed>(
        self,
        capability: OperatorCapability<'portfolio, 'transaction, P>,
        arbitration: ArbitrationUsed,
    ) -> super::OperatorSelectionResult<'portfolio, 'transaction, P, ArbitrationUsed> {
        if let Err(cause) = self.validate(&capability) {
            return Err(Box::new(OperatorSelectionRejection {
                capability,
                arbitration,
                cause,
            }));
        }
        Ok(SelectedOperator {
            capability,
            arbitration,
        })
    }

    /// The immutable declaration borrowed by this transaction's menu.
    pub const fn declaration(&self) -> &'portfolio DeclaredPortfolio<P> {
        self.portfolio
    }

    fn validate(
        &self,
        capability: &OperatorCapability<'portfolio, 'transaction, P>,
    ) -> Result<(), OperatorSelectionError> {
        if capability.run != self.run {
            return Err(OperatorSelectionError::RunBindingMismatch {
                expected: self.run_ordinal,
                observed: capability.run_ordinal,
            });
        }
        if !ptr::eq(capability.portfolio, self.portfolio) {
            return Err(OperatorSelectionError::PortfolioBindingMismatch {
                expected: declared_names(self.portfolio),
                observed: declared_names(capability.portfolio),
            });
        }
        if capability.menu != self.menu {
            return Err(OperatorSelectionError::MenuBindingMismatch {
                expected: self.transaction,
                observed: capability.transaction,
                private_binding: DistinctPrivateBinding,
            });
        }
        if capability.transaction != self.transaction {
            return Err(OperatorSelectionError::TransactionMismatch {
                expected: self.transaction,
                observed: capability.transaction,
            });
        }
        if !ptr::eq(capability.transaction_scope, self.transaction_scope) {
            return Err(OperatorSelectionError::TransactionScopeMismatch {
                expected: self.transaction,
                observed: capability.transaction,
                private_binding: DistinctPrivateBinding,
            });
        }
        let descriptor_matches = usize::try_from(capability.ordinal.0)
            .ok()
            .and_then(|index| self.portfolio.get(index))
            .is_some_and(|descriptor| ptr::eq(descriptor, capability.descriptor));
        if !descriptor_matches {
            let expected = usize::try_from(capability.ordinal.0)
                .ok()
                .and_then(|index| self.portfolio.get(index))
                .map(|descriptor| descriptor.name().clone());
            return Err(OperatorSelectionError::DescriptorMismatch {
                ordinal: capability.ordinal,
                expected,
                observed: capability.descriptor.name().clone(),
            });
        }
        if capability.ordinal.0 >= self.next {
            return Err(OperatorSelectionError::CapabilityNotIssued {
                ordinal: capability.ordinal,
                issued_count: self.next,
            });
        }
        Ok(())
    }
}

/// Readable proof that two private capability authorities were distinct.
///
/// The public fact intentionally carries no pointer, token, digest, or other
/// forgeable source identity. The kernel mints it only after a direct private
/// witness comparison fails, including when both readable transaction
/// ordinals happen to coincide.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DistinctPrivateBinding;

fn declared_names<P: Problem>(portfolio: &DeclaredPortfolio<P>) -> Vec<super::OperatorName> {
    portfolio
        .operators()
        .iter()
        .map(|descriptor| descriptor.name().clone())
        .collect()
}

/// An unforgeable operator capability issued by one [`OperatorMenu`].
///
/// This type is intentionally neither `Clone` nor `Copy`. It has no public
/// constructor, and its lifetime ties it to the transaction's declaration.
///
/// ```compile_fail
/// use constraint_solver_lns::{OperatorCapability, Problem};
/// fn cannot_clone<P: Problem>(capability: OperatorCapability<'_, '_, P>) {
///     let _ = capability.clone();
/// }
/// ```
pub struct OperatorCapability<'portfolio, 'transaction, P: Problem> {
    run: *const (),
    run_ordinal: RunOrdinal,
    portfolio: &'portfolio DeclaredPortfolio<P>,
    menu: *const (),
    transaction: TransactionOrdinal,
    ordinal: OperatorOrdinal,
    index: usize,
    descriptor: &'portfolio OperatorDescriptor,
    transaction_scope: &'transaction TransactionScopeToken,
}

impl<P: Problem> fmt::Debug for OperatorCapability<'_, '_, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OperatorCapability")
            .field("ordinal", &self.ordinal)
            .field("transaction", &self.transaction)
            .finish_non_exhaustive()
    }
}

impl<'portfolio, P: Problem> OperatorCapability<'portfolio, '_, P> {
    /// Readable declaration position for evidence only.
    pub const fn ordinal(&self) -> OperatorOrdinal {
        self.ordinal
    }

    /// Readable operator descriptor for policy inspection.
    pub const fn descriptor(&self) -> &'portfolio OperatorDescriptor {
        self.descriptor
    }

    pub(crate) const fn index(&self) -> usize {
        self.index
    }
}

/// The typed result of consuming one operator capability.
pub struct SelectedOperator<'portfolio, 'transaction, P: Problem, ArbitrationUsed> {
    capability: OperatorCapability<'portfolio, 'transaction, P>,
    arbitration: ArbitrationUsed,
}

impl<P: Problem, ArbitrationUsed> fmt::Debug for SelectedOperator<'_, '_, P, ArbitrationUsed>
where
    ArbitrationUsed: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SelectedOperator")
            .field("ordinal", &self.capability.ordinal)
            .field("arbitration", &self.arbitration)
            .finish()
    }
}

impl<P: Problem, ArbitrationUsed> SelectedOperator<'_, '_, P, ArbitrationUsed> {
    /// Readable declaration position for transaction evidence.
    pub const fn ordinal(&self) -> OperatorOrdinal {
        self.capability.ordinal
    }

    /// Returns the exact typed arbitration work value.
    pub const fn arbitration(&self) -> &ArbitrationUsed {
        &self.arbitration
    }

    pub(crate) fn into_parts(
        self,
        selection_rng: Option<deterministic_rng::RngEvidence>,
    ) -> (usize, ArbitrationUsed, SelectedOperatorEvidence) {
        let evidence = SelectedOperatorEvidence::new(
            self.capability.ordinal,
            self.capability.descriptor.name().clone(),
            declared_names(self.capability.portfolio),
            selection_rng,
        );
        (self.capability.index(), self.arbitration, evidence)
    }
}

/// Why a capability could not be consumed by a menu.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum OperatorSelectionError {
    /// The capability was minted for another engine run.
    #[error("operator capability run mismatch: expected {expected:?}, observed {observed:?}")]
    RunBindingMismatch {
        /// Engine run owning the receiving menu.
        expected: RunOrdinal,
        /// Engine run retained by the capability.
        observed: RunOrdinal,
    },
    /// The capability was minted from another portfolio declaration.
    #[error("operator capability portfolio mismatch: expected {expected:?}, observed {observed:?}")]
    PortfolioBindingMismatch {
        /// Receiving menu declaration in stable order.
        expected: Vec<super::OperatorName>,
        /// Capability declaration in stable order.
        observed: Vec<super::OperatorName>,
    },
    /// The capability was minted by another transaction's menu.
    #[error(
        "operator capability menu mismatch: expected transaction {expected:?}, observed {observed:?}"
    )]
    MenuBindingMismatch {
        /// Transaction owning the receiving menu.
        expected: TransactionOrdinal,
        /// Transaction retained by the capability's menu.
        observed: TransactionOrdinal,
        /// Kernel-minted fact preserving the otherwise private distinction.
        private_binding: DistinctPrivateBinding,
    },
    /// The transaction occurrence disagreed with this menu.
    #[error(
        "operator capability transaction mismatch: expected {expected:?}, observed {observed:?}"
    )]
    TransactionMismatch {
        /// Transaction owned by this menu.
        expected: TransactionOrdinal,
        /// Transaction retained by the rejected capability.
        observed: TransactionOrdinal,
    },
    /// The capability's private transaction witness disagreed.
    #[error(
        "operator capability transaction-scope mismatch: expected {expected:?}, observed {observed:?}"
    )]
    TransactionScopeMismatch {
        /// Transaction owning the receiving scope.
        expected: TransactionOrdinal,
        /// Transaction retained by the capability's scope.
        observed: TransactionOrdinal,
        /// Kernel-minted fact preserving the otherwise private distinction.
        private_binding: DistinctPrivateBinding,
    },
    /// The descriptor did not occupy the retained declaration position.
    #[error(
        "operator capability descriptor mismatch at {ordinal:?}: expected {expected:?}, observed {observed}"
    )]
    DescriptorMismatch {
        /// Retained declaration position.
        ordinal: OperatorOrdinal,
        /// Declared name occupying the ordinal, if present.
        expected: Option<super::OperatorName>,
        /// Name retained by the rejected capability.
        observed: super::OperatorName,
    },
    /// The capability had not been issued before selection.
    #[error(
        "operator capability ordinal {ordinal:?} was not among {issued_count} issued capabilities"
    )]
    CapabilityNotIssued {
        /// Retained declaration position.
        ordinal: OperatorOrdinal,
        /// Number of capabilities issued by this menu.
        issued_count: u32,
    },
}

/// Non-cloneable authority retaining a rejected capability and exact arbitration work.
pub struct OperatorSelectionRejection<'portfolio, 'transaction, P: Problem, ArbitrationUsed> {
    capability: OperatorCapability<'portfolio, 'transaction, P>,
    arbitration: ArbitrationUsed,
    cause: OperatorSelectionError,
}

impl<P: Problem, ArbitrationUsed: fmt::Debug> fmt::Debug
    for OperatorSelectionRejection<'_, '_, P, ArbitrationUsed>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OperatorSelectionRejection")
            .field("ordinal", &self.capability.ordinal)
            .field("arbitration", &self.arbitration)
            .field("cause", &self.cause)
            .finish_non_exhaustive()
    }
}

impl<P: Problem, ArbitrationUsed> OperatorSelectionRejection<'_, '_, P, ArbitrationUsed> {
    /// Exact typed validation cause.
    pub const fn cause(&self) -> &OperatorSelectionError {
        &self.cause
    }

    /// Exact arbitration work supplied with the rejected capability.
    pub const fn arbitration(&self) -> &ArbitrationUsed {
        &self.arbitration
    }

    /// Declaration position retained by the rejected capability.
    pub const fn ordinal(&self) -> OperatorOrdinal {
        self.capability.ordinal
    }

    /// Descriptor retained by the rejected capability.
    pub const fn descriptor(&self) -> &OperatorDescriptor {
        self.capability.descriptor
    }

    pub(crate) fn into_evidence(
        self,
        selection_rng: Option<deterministic_rng::RngEvidence>,
    ) -> OperatorSelectionRejectionEvidence<ArbitrationUsed> {
        OperatorSelectionRejectionEvidence {
            arbitration: self.arbitration,
            cause: self.cause,
            selected: SelectedOperatorEvidence::new(
                self.capability.ordinal,
                self.capability.descriptor.name().clone(),
                declared_names(self.capability.portfolio),
                selection_rng,
            ),
        }
    }
}

/// Owned facts produced by consuming a rejected selection authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperatorSelectionRejectionEvidence<ArbitrationUsed> {
    /// Exact arbitration work submitted with the rejected capability.
    pub arbitration: ArbitrationUsed,
    /// Exact capability-validation cause.
    pub cause: OperatorSelectionError,
    /// Readable attribution retained from the rejected capability.
    pub selected: SelectedOperatorEvidence,
}
