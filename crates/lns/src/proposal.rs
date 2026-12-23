// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Borrow-scoped proposal capabilities.
//!
//! The implementation is split into private, concept-named modules while
//! this root keeps the public proposal vocabulary in one discoverable place.

#![expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "sealed capabilities expose fields only to the sibling lifecycle validator"
)]

mod candidate;
mod context;
mod data;
mod menu;
mod stages;
mod terminal;

pub use candidate::{CandidateAttempt, CandidateSubmission};
pub use context::{ProposalContext, UnavailableCause};
pub use data::{ProposalData, ProposalDecision, UnavailableAction};
pub use menu::{ActionCapability, Actions, ProposalMenu};
pub use stages::{RealizedAction, RepairConstructed, SelectedAction};
pub use terminal::{
    AccountingRejectionFacts, ActionFacts, CompletionErrorFacts, PrefixErrorFacts,
    ProposalProgressFacts, ProposalStep, ProposalTerminal, ProposalTerminalFacts,
    RelationPrefixFacts,
};

/// Private concrete-run ownership binding.
///
/// Its address is checked only while the engine owns it. It is not serialized,
/// compared as domain evidence, or exposed as a semantic identity.
pub(crate) struct RunBinding {
    run: crate::RunOrdinal,
    occupied: bool,
}

impl RunBinding {
    pub(crate) const fn new(run: crate::RunOrdinal) -> Self {
        Self {
            run,
            occupied: true,
        }
    }

    pub(crate) const fn is_occupied(&self) -> bool {
        self.occupied
    }

    pub(crate) const fn run(&self) -> crate::RunOrdinal {
        self.run
    }
}

/// Immutable engine-owned root carried through one proposal transaction.
///
/// Evolving requested, realized, attempted, and changed facts live in their
/// consuming proposal stages. This root only binds those stages to the run,
/// problem, inventory, current state, and sealed menu that issued them.
pub(crate) struct ProposalRoot<'menu, P: crate::search::Problem> {
    pub(crate) binding: &'menu RunBinding,
    pub(crate) problem: &'menu P,
    pub(crate) inventory: &'menu P::Inventory,
    pub(crate) current_key: &'menu P::StateKey,
    pub(crate) menu: &'menu P::Menu,
    pub(crate) state: crate::event::StateOrdinal,
}
