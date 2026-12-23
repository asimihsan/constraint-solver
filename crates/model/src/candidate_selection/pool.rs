// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0
//! One bounded, deterministic authority for candidate-pool retention.
//!
//! Backends produce scored entries; this module decides which entries survive.
//! The coverage policy is deliberately a tie policy: an entry with a worse
//! score can never displace a better score. Keeping the mechanism here lets
//! the exhaustive proof backend and specialized backends exercise the same
//! contract without importing product-specific concepts.

use std::{cmp::Ordering, num::NonZeroUsize};

use serde::{Deserialize, Serialize};

#[cfg(feature = "search-study")]
mod pool_search_study;

mod pool_coverage;
use pool_coverage::CoverageScratch;

#[cfg(feature = "retention-study")]
mod pool_coverage_reference;

#[cfg(feature = "retention-study")]
pub use pool_coverage_reference::AssignmentCoverageStudyMechanism;

/// A scored assignment offered to a bounded candidate pool.
pub trait AssignmentPoolEntry: Clone {
    /// Dense objective used for primary ranking. Lower is better.
    fn pool_score(&self) -> i128;
    /// Stable canonical assignment key. Lower is better.
    fn pool_canonical_key(&self) -> &[(usize, usize)];
    /// One `(item, candidate)` value for every selected item.
    fn pool_choices(&self) -> &[(usize, usize)];
}

/// Borrowed metadata used to decide whether a lazy offer survives.
#[derive(Clone, Copy, Debug)]
pub struct AssignmentPoolMetadata<'entry> {
    score: i128,
    canonical: &'entry [(usize, usize)],
    choices: &'entry [(usize, usize)],
}

impl<'entry> AssignmentPoolMetadata<'entry> {
    /// Creates metadata from one entry's complete ranking view.
    #[must_use]
    pub const fn new(
        score: i128,
        canonical: &'entry [(usize, usize)],
        choices: &'entry [(usize, usize)],
    ) -> Self {
        Self {
            score,
            canonical,
            choices,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct OwnedPoolMetadata {
    score: i128,
    canonical: Vec<(usize, usize)>,
    choices: Vec<(usize, usize)>,
}

impl OwnedPoolMetadata {
    fn from(metadata: AssignmentPoolMetadata<'_>) -> Self {
        Self {
            score: metadata.score,
            canonical: metadata.canonical.to_vec(),
            choices: metadata.choices.to_vec(),
        }
    }

    fn validate<T: AssignmentPoolEntry>(self, entry: &T) -> Result<(), PoolRetentionError> {
        if self.score != entry.pool_score() {
            return Err(PoolRetentionError::ScoreMismatch {
                offered: self.score,
                materialized: entry.pool_score(),
            });
        }
        if self.canonical != entry.pool_canonical_key() {
            return Err(PoolRetentionError::CanonicalKeyMismatch {
                offered: self.canonical,
                materialized: entry.pool_canonical_key().to_vec(),
            });
        }
        if self.choices != entry.pool_choices() {
            return Err(PoolRetentionError::ChoicesMismatch {
                offered: self.choices,
                materialized: entry.pool_choices().to_vec(),
            });
        }
        Ok(())
    }
}

/// A single owner of lazy pool metadata and eventual materialization.
///
/// Keeping both operations on one object gives the pool one offer boundary;
/// `BoundedCandidatePool` still validates that the materialized entry agrees
/// before it mutates archive membership.
pub trait LazyAssignmentPoolEntry {
    /// Materialized entry type owned by the offer.
    type Entry: AssignmentPoolEntry;

    /// Returns the metadata for the entry this offer will materialize.
    fn pool_metadata(&self) -> AssignmentPoolMetadata<'_>;

    /// Materializes the entry after the pool admits it.
    fn materialize(self) -> Self::Entry;
}

/// A typed mismatch between an offer's admission metadata and its materialized
/// entry. The archive is unchanged when this is returned.
#[derive(
    Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, thiserror::Error,
)]
pub enum PoolRetentionError {
    /// The dense objective changed during materialization.
    #[error("pool offer score changed from {offered} to {materialized}")]
    ScoreMismatch {
        /// Score used for admission.
        offered: i128,
        /// Score exposed by the materialized entry.
        materialized: i128,
    },
    /// The canonical ordering key changed during materialization.
    #[error("pool offer canonical key changed")]
    CanonicalKeyMismatch {
        /// Key used for admission.
        offered: Vec<(usize, usize)>,
        /// Key exposed by the materialized entry.
        materialized: Vec<(usize, usize)>,
    },
    /// The assignment choices used for coverage changed during materialization.
    #[error("pool offer choices changed")]
    ChoicesMismatch {
        /// Choices used for admission.
        offered: Vec<(usize, usize)>,
        /// Choices exposed by the materialized entry.
        materialized: Vec<(usize, usize)>,
    },
}

/// Counters proving how much the coverage policy did.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PoolRetentionStats {
    /// Number of offered entries considered after the initial capacity fill.
    pub comparisons: u64,
    /// Number of evictions evaluated for tied entries.
    pub eviction_evaluations: u64,
    /// Number of accepted entries that used assignment coverage.
    pub coverage_replacements: u64,
    /// Assignment pairs whose Hamming distance was evaluated, including rejection.
    pub hamming_evaluations: u64,
    /// Individual choice coordinates compared by those Hamming evaluations.
    pub hamming_coordinates: u64,
}

/// Equal-score retention policy for candidate-selection pools.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionPoolPolicy {
    /// Keep the canonical score-plus-assignment prefix.
    #[default]
    CanonicalAssignmentOrder,
    /// Keep a deterministic diverse subset at the cutoff score.
    AssignmentCoverage,
}

/// A bounded archive whose storage never exceeds `capacity`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundedCandidatePool<T: AssignmentPoolEntry> {
    capacity: NonZeroUsize,
    retention: RetentionState,
    entries: Vec<T>,
    stats: PoolRetentionStats,
    cutoff_score: Option<i128>,
    worst_index: usize,
}

#[cfg_attr(
    feature = "search-study",
    expect(
        clippy::multiple_inherent_impl,
        reason = "benchmark observers are separate from the retained pool operations"
    )
)]
impl<T: AssignmentPoolEntry> BoundedCandidatePool<T> {
    /// Creates an empty pool. The type makes zero capacity unrepresentable.
    #[must_use]
    pub fn new(capacity: NonZeroUsize, policy: CandidateSelectionPoolPolicy) -> Self {
        Self {
            capacity,
            retention: RetentionState::from(policy),
            // Do not reserve from the requested capacity. Requests may be
            // deliberately very large while the model is tiny; retention is
            // the authority that bounds materialized entries, not allocation
            // at construction time.
            entries: Vec::new(),
            stats: PoolRetentionStats::default(),
            cutoff_score: None,
            worst_index: 0,
        }
    }

    /// Creates a pool with an explicitly selected retention-study mechanism.
    ///
    /// This comparison hook is feature-gated and does not participate in the
    /// normal solver API. Ordinary construction remains permanently on the
    /// incremental mechanism.
    #[cfg(feature = "retention-study")]
    #[must_use]
    pub fn new_for_study(
        capacity: NonZeroUsize,
        policy: CandidateSelectionPoolPolicy,
        mechanism: AssignmentCoverageStudyMechanism,
    ) -> Self {
        Self {
            capacity,
            retention: RetentionState::for_study(policy, mechanism),
            entries: Vec::new(),
            stats: PoolRetentionStats::default(),
            cutoff_score: None,
            worst_index: 0,
        }
    }

    /// Number of entries retained.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns whether the pool is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns retention counters.
    #[must_use]
    pub const fn stats(&self) -> PoolRetentionStats {
        self.stats
    }

    /// Offers one complete scored assignment to the single retention authority.
    pub fn offer(&mut self, entry: T) {
        let metadata = AssignmentPoolMetadata::new(
            entry.pool_score(),
            entry.pool_canonical_key(),
            entry.pool_choices(),
        );
        if let Some(insertion) = self.admit(metadata) {
            self.insert(insertion, entry);
        }
    }

    fn insert(&mut self, insertion: PoolInsertion, entry: T) {
        match insertion {
            PoolInsertion::Append => self.entries.push(entry),
            PoolInsertion::Replace { index, coverage } => {
                self.entries[index] = entry;
                if coverage {
                    self.stats.coverage_replacements =
                        self.stats.coverage_replacements.saturating_add(1);
                }
            }
        }
        self.refresh_indices();
    }

    /// Offers a typed lazy entry and materializes it only if it is admitted.
    ///
    /// Search backends often need an expensive snapshot to build `T`. Keeping
    /// this admission decision here means rejected tied assignments do not
    /// allocate their snapshot, while the accepted snapshot is checked against
    /// exactly the metadata that admitted it.
    pub fn offer_lazy<O>(&mut self, offer: O) -> Result<(), PoolRetentionError>
    where
        O: LazyAssignmentPoolEntry<Entry = T>,
    {
        let admission = {
            let metadata = offer.pool_metadata();
            let insertion = self.admit(metadata);
            insertion.map(|admission| (admission, OwnedPoolMetadata::from(metadata)))
        };
        let Some((insertion, offered)) = admission else {
            return Ok(());
        };
        let entry = offer.materialize();
        offered.validate(&entry)?;
        self.insert(insertion, entry);
        Ok(())
    }

    /// Consumes the archive in public score/canonical order.
    #[must_use]
    pub fn into_sorted(mut self) -> (Vec<T>, PoolRetentionStats) {
        self.entries.sort_by(compare_canonical);
        (self.entries, self.stats)
    }

    fn admit(&mut self, metadata: AssignmentPoolMetadata<'_>) -> Option<PoolInsertion> {
        if self.entries.len() < self.capacity.get() {
            return Some(PoolInsertion::Append);
        }
        self.stats.comparisons = self.stats.comparisons.saturating_add(1);
        let cutoff = self.cutoff_score?;
        if metadata.score > cutoff {
            return None;
        }

        let incoming = PoolProbe::from(metadata);
        let coverage = matches!(&self.retention, RetentionState::AssignmentCoverage(_));
        let eviction = if coverage && metadata.score == cutoff {
            self.coverage_eviction_index(cutoff, &incoming)
        } else {
            let worst = self.worst_index;
            (compare_probe(&incoming, &self.entries[worst]).is_lt()).then_some(worst)
        };
        let evict = eviction?;
        Some(PoolInsertion::Replace {
            index: evict,
            coverage: coverage && metadata.score == cutoff,
        })
    }

    fn refresh_indices(&mut self) {
        self.cutoff_score = self
            .entries
            .iter()
            .map(AssignmentPoolEntry::pool_score)
            .max();
        self.worst_index = self
            .entries
            .iter()
            .enumerate()
            .max_by(|(_, left), (_, right)| compare_canonical(*left, *right))
            .map_or(0, |(index, _)| index);
    }

    fn coverage_eviction_index(&mut self, cutoff: i128, incoming: &PoolProbe<'_>) -> Option<usize> {
        // Coverage is a tie-breaker, never permission to lose the canonical
        // elite. A new tied entry that is canonically better than the current
        // elite must enter even if it reduces the diversity tuple.
        if self
            .entries
            .iter()
            .min_by(|left, right| compare_canonical(*left, *right))
            .is_some_and(|elite| compare_probe(incoming, elite).is_lt())
        {
            return Some(self.worst_index);
        }
        let eligible = self
            .entries
            .iter()
            .filter(|entry| entry.pool_score() == cutoff)
            .count();
        self.stats.eviction_evaluations = self
            .stats
            .eviction_evaluations
            .saturating_add(u64::try_from(eligible).unwrap_or(u64::MAX));
        let scratch = match &mut self.retention {
            RetentionState::AssignmentCoverage(AssignmentCoverageRetention::Incremental(
                scratch,
            )) => scratch,
            #[cfg(feature = "retention-study")]
            RetentionState::AssignmentCoverage(AssignmentCoverageRetention::OriginalReference) => {
                return pool_coverage_reference::choose(
                    &self.entries,
                    cutoff,
                    incoming,
                    &mut self.stats,
                );
            }
            RetentionState::Canonical => return None,
        };
        scratch.choose(&self.entries, cutoff, incoming, &mut self.stats)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum RetentionState {
    Canonical,
    AssignmentCoverage(AssignmentCoverageRetention),
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum AssignmentCoverageRetention {
    Incremental(Box<CoverageScratch>),
    #[cfg(feature = "retention-study")]
    OriginalReference,
}

impl From<CandidateSelectionPoolPolicy> for RetentionState {
    fn from(policy: CandidateSelectionPoolPolicy) -> Self {
        match policy {
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder => Self::Canonical,
            CandidateSelectionPoolPolicy::AssignmentCoverage => {
                Self::AssignmentCoverage(AssignmentCoverageRetention::Incremental(Box::default()))
            }
        }
    }
}

#[cfg(feature = "retention-study")]
impl RetentionState {
    fn for_study(
        policy: CandidateSelectionPoolPolicy,
        mechanism: AssignmentCoverageStudyMechanism,
    ) -> Self {
        match (policy, mechanism) {
            (CandidateSelectionPoolPolicy::CanonicalAssignmentOrder, _) => Self::Canonical,
            (
                CandidateSelectionPoolPolicy::AssignmentCoverage,
                AssignmentCoverageStudyMechanism::OriginalReference,
            ) => Self::AssignmentCoverage(AssignmentCoverageRetention::OriginalReference),
            (
                CandidateSelectionPoolPolicy::AssignmentCoverage,
                AssignmentCoverageStudyMechanism::Incremental,
            ) => Self::AssignmentCoverage(AssignmentCoverageRetention::Incremental(Box::default())),
        }
    }
}

enum PoolInsertion {
    Append,
    Replace { index: usize, coverage: bool },
}

#[derive(Clone, Debug)]
pub(super) struct PoolProbe<'entry> {
    score: i128,
    canonical: &'entry [(usize, usize)],
    choices: &'entry [(usize, usize)],
}

impl<'entry> From<AssignmentPoolMetadata<'entry>> for PoolProbe<'entry> {
    fn from(metadata: AssignmentPoolMetadata<'entry>) -> Self {
        Self {
            score: metadata.score,
            canonical: metadata.canonical,
            choices: metadata.choices,
        }
    }
}

impl AssignmentPoolEntry for PoolProbe<'_> {
    fn pool_score(&self) -> i128 {
        self.score
    }

    fn pool_canonical_key(&self) -> &[(usize, usize)] {
        self.canonical
    }

    fn pool_choices(&self) -> &[(usize, usize)] {
        self.choices
    }
}

fn compare_canonical(
    left: &impl AssignmentPoolEntry,
    right: &impl AssignmentPoolEntry,
) -> Ordering {
    compare_score_then_key(left.pool_score(), right.pool_score(), || {
        left.pool_canonical_key().cmp(right.pool_canonical_key())
    })
}

fn compare_probe<T: AssignmentPoolEntry>(left: &PoolProbe<'_>, right: &T) -> Ordering {
    compare_canonical(left, right)
}

fn compare_score_then_key(left: i128, right: i128, key: impl FnOnce() -> Ordering) -> Ordering {
    left.cmp(&right).then_with(key)
}

#[cfg(test)]
#[path = "pool_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "pool_reference_tests.rs"]
mod reference_tests;

#[cfg(test)]
#[path = "coverage_laws_tests.rs"]
mod coverage_laws_tests;
