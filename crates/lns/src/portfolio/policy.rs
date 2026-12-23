// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Pure portfolio-selection policy boundary.

use deterministic_rng::DeterministicRng;

use super::{OperatorMenu, OperatorSelectionRejection, SelectedOperator};
use crate::search::Problem;

/// A pure portfolio policy boundary.
///
/// The policy receives only its associated read-only policy view. The
/// portfolio implementation performs the role projection and requires this
/// type to equal the portfolio state's view.
pub trait PortfolioSelectionPolicy<P: Problem> {
    /// Read-only state visible to this selector.
    type PolicyView: ?Sized;
    /// Typed work spent arbitrating the portfolio.
    type ArbitrationUsed;

    /// Selects from a multi-member menu using the dedicated portfolio stream.
    fn select<'portfolio, 'transaction>(
        &self,
        menu: OperatorMenu<'portfolio, 'transaction, P>,
        policy: &Self::PolicyView,
        rng: &mut DeterministicRng,
    ) -> OperatorSelectionResult<'portfolio, 'transaction, P, Self::ArbitrationUsed>;
}

/// Result of consuming one transaction-bound portfolio capability.
pub type OperatorSelectionResult<'portfolio, 'transaction, P, ArbitrationUsed> = Result<
    SelectedOperator<'portfolio, 'transaction, P, ArbitrationUsed>,
    Box<OperatorSelectionRejection<'portfolio, 'transaction, P, ArbitrationUsed>>,
>;
