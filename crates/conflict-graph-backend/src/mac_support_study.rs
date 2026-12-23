// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shadow measurements of reusable positive supports in ordinary MAC.

use std::{collections::BTreeMap, num::NonZeroUsize};

use constraint_solver_model::{CandidateSelectionOutcome, CandidateSelectionSolveRequest};
use serde::Serialize;

use crate::{domain_mask::SupportScan, state::DomainState};

/// Extra observations from the ordinary MAC traversal.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct MacSupportWork {
    /// Directed arcs allocated one potential positive-support slot each.
    pub slots: u64,
    /// Table payload bytes at this build's pointer width, excluding its allocator overhead.
    pub shadow_table_bytes: u64,
    /// Revisions whose source value was inactive, skipped before any support observation.
    pub inactive_sources: u64,
    /// Live source revisited without a previously discovered positive support.
    pub cold_scans: u64,
    /// Previously discovered support remains live.
    pub hits: u64,
    /// Previously discovered support no longer remains live.
    pub stale_misses: u64,
    /// All actual scans that found no support, including cold scans.
    pub unsupported_scans: u64,
    /// Words examined by the actual current search, including its singleton convention.
    pub full_scan_words: u64,
    /// Full scan words a valid remembered support could replace.
    pub full_scan_words_on_hits: u64,
    /// Hypothetical target liveness checks, including stale misses.
    pub liveness_probes: u64,
    /// Full scan words on hits minus all liveness probes, including stale probes.
    pub net_avoided_word_checks: i128,
    /// First supported logical word index in actual positive scans, including singleton ordinals.
    pub first_supported_word_counts: BTreeMap<u64, u64>,
}

/// Solve with the ordinary MAC traversal and an independent shadow observer.
///
/// The outcome carries the unmodified solver report. The work estimate counts
/// one liveness check per warm probe in the same units as the ordinary
/// support counter. It excludes table access, writes, and any wall-clock gain.
#[must_use]
pub fn solve(
    request: CandidateSelectionSolveRequest,
) -> (CandidateSelectionOutcome, MacSupportWork) {
    let mut work = MacSupportWork::default();
    let outcome = crate::backend::solve_mac_support_study(request, &mut work);
    (outcome, work)
}

pub(crate) struct Shadow {
    // A positive support can be looked up without inspecting the mask again:
    // the immutable forbidden relation was already checked by the scan that
    // produced it. Only target-domain membership can become stale.
    positive_ordinals: Vec<Option<NonZeroUsize>>,
    work: MacSupportWork,
}

impl Shadow {
    pub(crate) fn new(arcs: usize) -> Self {
        let positive_ordinals = vec![None; arcs];
        let work = MacSupportWork {
            slots: u64::try_from(arcs).unwrap_or(u64::MAX),
            shadow_table_bytes: u64::try_from(std::mem::size_of_val(positive_ordinals.as_slice()))
                .unwrap_or(u64::MAX),
            ..MacSupportWork::default()
        };
        Self {
            positive_ordinals,
            work,
        }
    }

    pub(crate) fn note_inactive_source(&mut self) {
        self.work.inactive_sources += 1;
    }

    pub(crate) fn scan(
        &mut self,
        arc: usize,
        target: &DomainState,
        forbidden: &[u64],
    ) -> SupportScan {
        let (scan, first_support) = target.support_scan_with_witness(forbidden);
        self.work.full_scan_words = self
            .work
            .full_scan_words
            .saturating_add(scan.words_examined);
        if let Some(ordinal) = first_support {
            let word = u64::try_from(ordinal >> 6_usize).unwrap_or(u64::MAX);
            *self
                .work
                .first_supported_word_counts
                .entry(word)
                .or_default() += 1;
        } else {
            self.work.unsupported_scans += 1;
        }

        let residue = &mut self.positive_ordinals[arc];
        let hit = if let Some(encoded) = residue {
            self.work.liveness_probes += 1;
            if target.contains(encoded.get() - 1) {
                self.work.hits += 1;
                self.work.full_scan_words_on_hits = self
                    .work
                    .full_scan_words_on_hits
                    .saturating_add(scan.words_examined);
                true
            } else {
                self.work.stale_misses += 1;
                false
            }
        } else {
            self.work.cold_scans += 1;
            false
        };
        if !hit && let Some(ordinal) = first_support {
            // An ordinal in a real prepared domain always leaves room for the
            // one-based encoding; keeping None also preserves scan semantics.
            *residue = ordinal.checked_add(1).and_then(NonZeroUsize::new);
        }
        // A failed search for support leaves the previous positive in place.
        // Trail restoration can make it live again at a later revisit.
        scan
    }

    pub(crate) fn finish(mut self) -> MacSupportWork {
        self.work.net_avoided_word_checks =
            i128::from(self.work.full_scan_words_on_hits) - i128::from(self.work.liveness_probes);
        self.work
    }
}

#[cfg(test)]
#[path = "mac_support_study_tests.rs"]
mod tests;
