// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! One prepared item's domain: its lifecycle, and the questions the
//! propagation loop asks about it.
//!
//! Separate from the solve-local trail and restoration in the parent module
//! because they are different concepts with different lifetimes: a
//! `DomainState` is a value, and `SearchState` is a solve.

use crate::domain_mask::{DomainMask, SupportScan};

/// Read-only lifecycle projection for one prepared item.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DomainStateKind {
    /// No candidate remains; the item is contradictory.
    Empty,
    /// More than one candidate remains.
    Open,
    /// A singleton awaits propagation.
    SingletonPending,
    /// A singleton has been propagated to a fixpoint.
    SingletonPropagated,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Lifecycle {
    Empty,
    Open(DomainMask),
    SingletonPending(usize),
    SingletonPropagated(usize),
}

/// Opaque lifecycle state. Constructors are backend-private so impossible
/// lifecycle/mask combinations cannot be created by callers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DomainState {
    lifecycle: Lifecycle,
}

impl DomainState {
    pub(crate) const fn empty() -> Self {
        Self {
            lifecycle: Lifecycle::Empty,
        }
    }

    pub(crate) fn open(mask: DomainMask) -> Self {
        debug_assert!(
            mask.count() > 1,
            "open lifecycle requires at least two candidates"
        );
        Self {
            lifecycle: Lifecycle::Open(mask),
        }
    }

    pub(crate) const fn pending(value: usize) -> Self {
        Self {
            lifecycle: Lifecycle::SingletonPending(value),
        }
    }

    pub(crate) const fn propagated(value: usize) -> Self {
        Self {
            lifecycle: Lifecycle::SingletonPropagated(value),
        }
    }

    /// Creates the honest lifecycle representation for a domain mask.
    pub(crate) fn from_mask(mask: DomainMask) -> Option<Self> {
        if mask.is_empty() {
            Some(Self::empty())
        } else if mask.is_singleton() {
            mask.singleton_ordinal().map(Self::pending)
        } else {
            Some(Self::open(mask))
        }
    }

    /// Returns the lifecycle without exposing internal mask storage.
    #[must_use]
    pub const fn kind(&self) -> DomainStateKind {
        match &self.lifecycle {
            Lifecycle::Empty => DomainStateKind::Empty,
            Lifecycle::Open(_) => DomainStateKind::Open,
            Lifecycle::SingletonPending(_) => DomainStateKind::SingletonPending,
            Lifecycle::SingletonPropagated(_) => DomainStateKind::SingletonPropagated,
        }
    }

    /// Returns the complete represented mask words for read-only law checking.
    ///
    /// A single `u64` projection silently discarded ordinals above 63. The
    /// vector is a cold diagnostic view; search transitions continue to use
    /// the dense internal [`DomainMask`].
    #[must_use]
    pub fn mask_words(&self) -> Vec<u64> {
        match &self.lifecycle {
            Lifecycle::Empty => Vec::new(),
            Lifecycle::Open(mask) => mask.words().to_vec(),
            Lifecycle::SingletonPending(value) | Lifecycle::SingletonPropagated(value) => {
                DomainMask::singleton(*value).words().to_vec()
            }
        }
    }

    /// Materializes the domain as an owned mask.
    ///
    /// Wide masks allocate here, so this belongs on paths that are about to
    /// mutate the domain. Every read-only question — does a value remain, is there support
    /// outside a forbidden set, how many values would a mask remove — has a
    /// borrowing answer below, because the propagation loop asks those far more
    /// often than it prunes.
    pub(crate) fn mask(&self) -> DomainMask {
        match &self.lifecycle {
            Lifecycle::Empty => DomainMask::from_bits(0),
            Lifecycle::Open(mask) => mask.clone(),
            Lifecycle::SingletonPending(value) | Lifecycle::SingletonPropagated(value) => {
                DomainMask::singleton(*value)
            }
        }
    }

    /// Returns whether a value remains, without materializing a mask.
    #[must_use]
    pub(crate) fn contains(&self, ordinal: usize) -> bool {
        match &self.lifecycle {
            Lifecycle::Empty => false,
            Lifecycle::Open(mask) => mask.contains(ordinal),
            Lifecycle::SingletonPending(value) | Lifecycle::SingletonPropagated(value) => {
                *value == ordinal
            }
        }
    }

    #[cfg(feature = "search-study")]
    pub(crate) fn open_cardinality(&self) -> Option<u64> {
        match &self.lifecycle {
            Lifecycle::Open(mask) => Some(mask.count()),
            Lifecycle::Empty
            | Lifecycle::SingletonPending(_)
            | Lifecycle::SingletonPropagated(_) => None,
        }
    }

    /// Counts values this domain shares with `other`, without materializing a
    /// mask.
    #[must_use]
    pub(crate) fn intersection_count(&self, other: &[u64]) -> u64 {
        match &self.lifecycle {
            Lifecycle::Empty => 0,
            Lifecycle::Open(mask) => mask.intersection_count_words(other),
            Lifecycle::SingletonPending(value) | Lifecycle::SingletonPropagated(value) => {
                u64::from(DomainMask::contains_words(other, *value))
            }
        }
    }

    /// Answers the support question for one forbidden set.
    ///
    /// The scan is word-wise and allocation-free, and it reports how many words
    /// it examined so the caller can charge the work it actually did. The
    /// previous formulation enumerated the target's set bits one at a time and
    /// built three owned masks first, on every arc revision, before knowing
    /// whether the arc pruned anything.
    #[must_use]
    pub(crate) fn support_scan(&self, forbidden: &[u64]) -> SupportScan {
        self.scan_support(
            forbidden,
            #[cfg(feature = "search-study")]
            None,
        )
    }

    /// Retains the first support found by the existing scan.
    #[cfg(feature = "search-study")]
    pub(crate) fn support_scan_with_witness(
        &self,
        forbidden: &[u64],
    ) -> (SupportScan, Option<usize>) {
        let mut witness = None;
        let scan = self.scan_support(forbidden, Some(&mut witness));
        (scan, witness)
    }

    fn scan_support(
        &self,
        forbidden: &[u64],
        #[cfg(feature = "search-study")] witness: Option<&mut Option<usize>>,
    ) -> SupportScan {
        match &self.lifecycle {
            Lifecycle::Empty => SupportScan {
                supported: false,
                words_examined: 0,
            },
            Lifecycle::Open(mask) => mask.support_scan_words(
                forbidden,
                #[cfg(feature = "search-study")]
                witness,
            ),
            Lifecycle::SingletonPending(value) | Lifecycle::SingletonPropagated(value) => {
                let supported = !DomainMask::contains_words(forbidden, *value);
                #[cfg(feature = "search-study")]
                if supported && let Some(slot) = witness {
                    *slot = Some(*value);
                }
                SupportScan {
                    supported,
                    words_examined: 1,
                }
            }
        }
    }

    /// Returns the selected local ordinal when this state is singleton.
    #[must_use]
    pub fn singleton(&self) -> Option<usize> {
        match &self.lifecycle {
            Lifecycle::Empty => None,
            Lifecycle::Open(mask) => mask.singleton_ordinal(),
            Lifecycle::SingletonPending(value) | Lifecycle::SingletonPropagated(value) => {
                Some(*value)
            }
        }
    }

    pub(crate) const fn pending_state(&self) -> bool {
        matches!(self.lifecycle, Lifecycle::SingletonPending(_))
    }

    pub(crate) const fn is_empty(&self) -> bool {
        matches!(self.lifecycle, Lifecycle::Empty)
    }
}

/// Counts values lost across one domain replacement.
pub(super) fn removed_count(previous: &DomainState, next: &DomainState) -> u64 {
    match (&previous.lifecycle, &next.lifecycle) {
        (Lifecycle::Open(previous_mask), Lifecycle::Open(next_mask)) => {
            previous_mask.removed_count_words(next_mask.words())
        }
        (
            Lifecycle::Open(previous_mask),
            Lifecycle::SingletonPending(value) | Lifecycle::SingletonPropagated(value),
        ) => previous_mask
            .count()
            .saturating_sub(u64::from(previous_mask.contains(*value))),
        (Lifecycle::Open(previous_mask), Lifecycle::Empty) => previous_mask.count(),
        _ => 0,
    }
}
