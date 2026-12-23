// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use deterministic_rng::DeterministicRng;

use crate::event::TransactionOrdinal;
use crate::search::{EvaluatedState, Problem};

/// Why an offered action was unavailable during a transaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnavailableCause {
    /// The action was inapplicable to the current state.
    Inapplicable,
    /// The action's required backend was unavailable.
    BackendUnavailable,
}

/// Read-only proposal context for the current transaction.
pub struct ProposalContext<'run, P: Problem, View: ?Sized> {
    pub(crate) problem: &'run P,
    pub(crate) current: &'run EvaluatedState<P>,
    pub(crate) policy: &'run View,
    pub(crate) rng: &'run mut DeterministicRng,
    pub(crate) transaction: TransactionOrdinal,
}

impl<'run, P: Problem, View: ?Sized> ProposalContext<'run, P, View> {
    /// Problem being searched.
    pub const fn problem(&self) -> &P {
        self.problem
    }

    /// Evaluated current state this proposal is bound to.
    pub const fn current(&self) -> &EvaluatedState<P> {
        self.current
    }

    /// Read-only adaptive policy view.
    pub const fn policy(&self) -> &View {
        self.policy
    }

    /// Dedicated deterministic random stream for this run.
    pub fn rng(&mut self) -> &mut DeterministicRng {
        self.rng
    }

    /// Transaction occurrence being proposed.
    pub const fn transaction(&self) -> TransactionOrdinal {
        self.transaction
    }

    /// Splits the context into disjoint problem, state, policy, RNG, and occurrence borrows.
    pub fn into_parts(
        self,
    ) -> (
        &'run P,
        &'run EvaluatedState<P>,
        &'run View,
        &'run mut DeterministicRng,
        TransactionOrdinal,
    ) {
        (
            self.problem,
            self.current,
            self.policy,
            self.rng,
            self.transaction,
        )
    }
}
