// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Stable archive ordering helpers.

use super::ArchivedState;
use crate::{EvaluatedScore, LnsArchiveEntryReport};

pub(super) fn score_is_better(left: &EvaluatedScore, right: &EvaluatedScore) -> bool {
    left.score.values() < right.score.values()
}

fn compare_scores(
    left: &LnsArchiveEntryReport,
    right: &LnsArchiveEntryReport,
) -> std::cmp::Ordering {
    left.score.score.values().cmp(right.score.score.values())
}

pub(super) fn compare_for_eviction<StateSnapshot>(
    left: &ArchivedState<StateSnapshot>,
    left_index: usize,
    right: &ArchivedState<StateSnapshot>,
    right_index: usize,
) -> std::cmp::Ordering {
    compare_scores(&left.report, &right.report)
        .then_with(|| {
            left.report
                .accepted_iteration
                .cmp(&right.report.accepted_iteration)
        })
        .then_with(|| left.report.fingerprint.cmp(&right.report.fingerprint))
        .then_with(|| left_index.cmp(&right_index))
}

pub(super) fn sorted_entry_indexes<StateSnapshot>(
    entries: &[ArchivedState<StateSnapshot>],
) -> Vec<usize> {
    let mut indexes = (0..entries.len()).collect::<Vec<_>>();
    indexes.sort_by(|left, right| {
        compare_scores(&entries[*left].report, &entries[*right].report)
            .then_with(|| {
                entries[*left]
                    .report
                    .accepted_iteration
                    .cmp(&entries[*right].report.accepted_iteration)
            })
            .then_with(|| {
                entries[*left]
                    .report
                    .fingerprint
                    .cmp(&entries[*right].report.fingerprint)
            })
    });
    indexes
}

pub(super) fn sorted_entry_reports<StateSnapshot>(
    entries: &[ArchivedState<StateSnapshot>],
) -> Vec<LnsArchiveEntryReport> {
    sorted_entry_indexes(entries)
        .into_iter()
        .map(|index| entries[index].report.clone())
        .collect()
}
