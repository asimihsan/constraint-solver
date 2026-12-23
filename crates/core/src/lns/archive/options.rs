// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Public archive policy options.

use serde::{Deserialize, Serialize};

/// Default retained complete states for LNS archive restart.
pub const DEFAULT_ARCHIVE_CAPACITY: usize = 16;
/// Default non-improving iteration window before trying an archive restart.
pub const DEFAULT_ARCHIVE_RESTART_AFTER_NON_IMPROVING_ITERATIONS: u64 = 4;

/// Opt-in archive policy for complete accepted LNS states.
///
/// The default is deliberately useful: keep a small bounded elite archive and
/// restart from it after a short stagnation window. Domains that cannot provide
/// snapshots or fingerprints get typed archive-unavailable evidence instead of
/// silently falling back to partial repair artifacts.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsArchiveOptions {
    /// Maximum number of complete accepted states retained.
    #[serde(default = "default_archive_capacity")]
    pub capacity: usize,
    /// Consecutive non-improving iterations before a restart is attempted.
    #[serde(default = "default_restart_after_non_improving_iterations")]
    pub restart_after_non_improving_iterations: u64,
    /// Archive insertion and eviction policy.
    #[serde(default)]
    pub insertion_policy: LnsArchiveInsertionPolicy,
    /// Archive restart selection policy.
    #[serde(default)]
    pub selection_policy: LnsArchiveSelectionPolicy,
}

impl Default for LnsArchiveOptions {
    fn default() -> Self {
        Self::robust_default()
    }
}

impl LnsArchiveOptions {
    /// Strong default archive policy for general LNS runs.
    #[must_use]
    pub const fn robust_default() -> Self {
        Self {
            capacity: DEFAULT_ARCHIVE_CAPACITY,
            restart_after_non_improving_iterations:
                DEFAULT_ARCHIVE_RESTART_AFTER_NON_IMPROVING_ITERATIONS,
            insertion_policy: LnsArchiveInsertionPolicy::BestScoreThenDiversity,
            selection_policy: LnsArchiveSelectionPolicy::RoundRobinElite,
        }
    }

    /// Disables archive storage and archive restarts.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            capacity: 0,
            restart_after_non_improving_iterations: 0,
            insertion_policy: LnsArchiveInsertionPolicy::BestScoreThenDiversity,
            selection_policy: LnsArchiveSelectionPolicy::RoundRobinElite,
        }
    }

    /// Enables a bounded elite-state archive with the default restart trigger.
    #[must_use]
    pub const fn elite(capacity: usize) -> Self {
        Self {
            capacity,
            ..Self::robust_default()
        }
    }

    /// Sets the stagnation trigger for archive restarts.
    #[must_use]
    pub const fn with_restart_after_non_improving_iterations(
        mut self,
        restart_after_non_improving_iterations: u64,
    ) -> Self {
        self.restart_after_non_improving_iterations = restart_after_non_improving_iterations;
        self
    }

    /// Sets the archive restart selection policy.
    #[must_use]
    pub const fn with_selection_policy(
        mut self,
        selection_policy: LnsArchiveSelectionPolicy,
    ) -> Self {
        self.selection_policy = selection_policy;
        self
    }

    /// Sets the archive insertion and eviction policy.
    #[must_use]
    pub const fn with_insertion_policy(
        mut self,
        insertion_policy: LnsArchiveInsertionPolicy,
    ) -> Self {
        self.insertion_policy = insertion_policy;
        self
    }

    /// Returns whether archive storage is configured.
    #[must_use]
    pub const fn stores_entries(&self) -> bool {
        self.capacity > 0
    }

    /// Returns whether archive restart selection is configured.
    #[must_use]
    pub const fn restarts(&self) -> bool {
        self.stores_entries() && self.restart_after_non_improving_iterations > 0
    }
}

/// Bounded archive insertion policy.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsArchiveInsertionPolicy {
    /// Keep best-scoring states while preserving diversity keys when available.
    #[default]
    BestScoreThenDiversity,
    /// Keep only the best-scoring states.
    BestScoreOnly,
}

impl LnsArchiveInsertionPolicy {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::BestScoreThenDiversity => "best-score-then-diversity",
            Self::BestScoreOnly => "best-score-only",
        }
    }
}

/// Deterministic policy for selecting one archived state to restore.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsArchiveSelectionPolicy {
    /// Choose the best score, then the oldest accepted state.
    BestScoreThenOldest,
    /// Cycle through retained elite states in deterministic report order.
    #[default]
    RoundRobinElite,
    /// Choose one retained elite state with the solver RNG stream.
    SeededRandomElite,
}

impl LnsArchiveSelectionPolicy {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::BestScoreThenOldest => "best-score-then-oldest",
            Self::RoundRobinElite => "round-robin-elite",
            Self::SeededRandomElite => "seeded-random-elite",
        }
    }
}

const fn default_archive_capacity() -> usize {
    DEFAULT_ARCHIVE_CAPACITY
}

const fn default_restart_after_non_improving_iterations() -> u64 {
    DEFAULT_ARCHIVE_RESTART_AFTER_NON_IMPROVING_ITERATIONS
}
