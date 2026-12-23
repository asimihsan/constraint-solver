// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Archive capability detection.

use super::{LnsArchiveOptions, LnsArchiveStatus};
use crate::{
    EvaluatedScore,
    lns::{
        orchestrator::LnsProblem,
        score_state::{LnsScoreRole, LnsScoreStateError, validate_lns_score},
    },
};

pub(super) fn validate_entry(
    entry: &EvaluatedScore,
    current: &EvaluatedScore,
) -> Result<(), LnsScoreStateError> {
    validate_lns_score(
        entry,
        LnsScoreRole::ArchiveEntry,
        Some(current.score.schema().identity()),
    )
}

pub(super) fn archive_status<P, StateSnapshot>(
    problem: &P,
    options: &LnsArchiveOptions,
) -> LnsArchiveStatus
where
    P: LnsProblem<StateSnapshot = StateSnapshot>,
    StateSnapshot: Clone,
{
    if !options.stores_entries() {
        return LnsArchiveStatus::Disabled;
    }
    if problem.snapshot_state().is_none() {
        return LnsArchiveStatus::SnapshotUnavailable;
    }
    if problem.state_fingerprint().is_none() {
        return LnsArchiveStatus::FingerprintUnavailable;
    }
    LnsArchiveStatus::Enabled
}
