// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Final mutable-state policy for LNS runs.

use serde::{Deserialize, Serialize};

/// Marker snapshot type for domains that do not support best-state restoration.
///
/// Use this as `LnsProblem::StateSnapshot` when the domain intentionally keeps
/// the default `snapshot_state` and `restore_state` implementations.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct NoLnsStateSnapshot;

/// Policy for the mutable domain state left installed after an LNS run.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsFinalStatePolicy {
    /// Leave the latest accepted exploratory state installed.
    #[default]
    LastAccepted,
    /// Restore the best-known accepted state when the domain supplies snapshots.
    RestoreBestKnown,
}

impl LnsFinalStatePolicy {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LastAccepted => "last-accepted",
            Self::RestoreBestKnown => "restore-best-known",
        }
    }
}

/// Snapshot availability observed during an LNS run.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsStateSnapshotStatus {
    /// The final-state policy did not request snapshots.
    #[default]
    NotRequested,
    /// A snapshot for the best-known state was available.
    Available,
    /// The domain did not provide a snapshot for the best-known state.
    Unavailable,
}

impl LnsStateSnapshotStatus {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::NotRequested => "not-requested",
            Self::Available => "available",
            Self::Unavailable => "unavailable",
        }
    }
}

/// Domain-level restore failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsStateRestoreError {
    /// The domain does not support restoration.
    Unsupported,
    /// The domain rejected the supplied snapshot.
    Rejected,
}

/// Outcome of applying the configured final-state policy.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsFinalStateOutcome {
    /// The latest accepted state was returned.
    #[default]
    LatestAccepted,
    /// The best-known state was restored from a domain snapshot.
    RestoredBestKnown,
    /// Restoration was requested but no best-known snapshot was available.
    SnapshotUnavailable,
    /// Restoration was requested but the domain reported unsupported restore.
    RestoreUnsupported,
    /// Restoration was requested but the domain rejected the snapshot.
    RestoreRejected,
    /// Restoration ran, but the resulting score did not match the best score.
    RestoredScoreMismatch,
    /// Restoration reached the expected score but a different known state.
    RestoredFingerprintMismatch,
    /// Restoration ran, but the resulting state was not model-feasible.
    RestoredModelInfeasible,
    /// An archive restore and its compensation left a state without verified provenance.
    UnverifiedArchiveRecovery,
}

impl LnsFinalStateOutcome {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LatestAccepted => "latest-accepted",
            Self::RestoredBestKnown => "restored-best-known",
            Self::SnapshotUnavailable => "snapshot-unavailable",
            Self::RestoreUnsupported => "restore-unsupported",
            Self::RestoreRejected => "restore-rejected",
            Self::RestoredScoreMismatch => "restored-score-mismatch",
            Self::RestoredFingerprintMismatch => "restored-fingerprint-mismatch",
            Self::RestoredModelInfeasible => "restored-model-infeasible",
            Self::UnverifiedArchiveRecovery => "unverified-archive-recovery",
        }
    }
}

/// Final mutable-state evidence for one LNS run.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsFinalStateReport {
    /// Requested final-state policy.
    pub policy: LnsFinalStatePolicy,
    /// Best-known snapshot availability.
    pub snapshot_status: LnsStateSnapshotStatus,
    /// Final-state policy outcome.
    pub outcome: LnsFinalStateOutcome,
}
