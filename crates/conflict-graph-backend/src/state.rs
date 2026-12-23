// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Reversible domain state and trail transitions.

#![allow(
    clippy::field_scoped_visibility_modifiers,
    reason = "mutable state fields are shared only by the engine module"
)]

#[path = "state/domain.rs"]
mod domain;
use domain::removed_count;
pub use domain::{DomainState, DomainStateKind};

#[path = "state_logical.rs"]
mod logical;
pub(crate) use logical::{DenseContradiction, DenseLogicalTransition};

#[path = "state_agenda.rs"]
mod agenda;

#[path = "state/search_state.rs"]
mod search_state;
pub(crate) use search_state::SearchState;

#[derive(Clone, Debug)]
pub(crate) struct TrailEntry {
    pub(crate) item: usize,
    pub(crate) previous: DomainState,
}

/// Checkpoint for reversible domain and pending-queue mutations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct StateMark {
    domain_trail: usize,
    queue_trail: usize,
    logical_trail: usize,
}

/// Whether a replacement crossed one of the domain lifecycle boundaries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DomainTransitions {
    pub(crate) was_empty: bool,
    pub(crate) is_empty: bool,
    pub(crate) was_singleton: bool,
    pub(crate) is_singleton: bool,
}

/// Complete fact returned by the single domain mutation authority.
///
/// Inference agendas are intentionally absent. Consumers decide whether a
/// pending singleton should enter their solve-local workspace, while this
/// value remains a lossless account of the mutation itself.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct DomainChange {
    pub(crate) item: usize,
    pub(crate) after_kind: DomainStateKind,
    pub(crate) removed_count: u64,
    pub(crate) transitions: DomainTransitions,
}

impl DomainChange {
    fn new(item: usize, before: &DomainState, after: &DomainState) -> Self {
        let before_kind = before.kind();
        let after_kind = after.kind();
        Self {
            item,
            transitions: DomainTransitions {
                was_empty: before_kind == DomainStateKind::Empty,
                is_empty: after_kind == DomainStateKind::Empty,
                was_singleton: before_kind.is_singleton(),
                is_singleton: after_kind.is_singleton(),
            },
            after_kind,
            removed_count: removed_count(before, after),
        }
    }
}

impl DomainStateKind {
    const fn is_singleton(self) -> bool {
        matches!(self, Self::SingletonPending | Self::SingletonPropagated)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RestorationFailure {
    DomainMarkBeyondTrail {
        mark: usize,
        trail: usize,
    },
    QueueMarkBeyondTrail {
        mark: usize,
        trail: usize,
    },
    LogicalMarkBeyondTrail {
        mark: usize,
        trail: usize,
    },
    EnqueueMismatch {
        expected: usize,
        observed: Option<usize>,
    },
    QueueNotEmpty {
        len: usize,
    },
    PendingDomain {
        item: usize,
    },
    DomainItemMissing {
        item: usize,
        domain_count: usize,
    },
}
