// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Evidence for the state returned after the run closes.

use crate::{EvaluatedScore, StateFingerprint};
use serde::{Deserialize, Serialize};

use super::{DecisionRecordOrdinal, SearchStateVisitIdentity};

/// Source selected for the mutable state returned to the caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalReturnedStateSource {
    /// Last accepted searchable state.
    LastAccepted,
    /// Best-known snapshot.
    BestKnown,
    /// Run-start snapshot.
    RunStart,
    /// Final committed pre-LNS seed before any ordinary LNS acceptance.
    PreLnsSeed,
    /// State left installed after an archive or terminal restore could not be compensated.
    FailedRestoreResidue,
}

/// Unique terminal closure; it never establishes another searchable visit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TerminalReturnedStateTransition {
    /// Gap-free final record ordinal.
    pub record_ordinal: DecisionRecordOrdinal,
    /// Last searchable state before returned-state resolution.
    pub last_searchable_visit: SearchStateVisitIdentity,
    /// Chosen returned-state source.
    pub source: TerminalReturnedStateSource,
    /// Requested terminal restore outcome, when restoration was attempted.
    pub requested_restore_outcome: Option<crate::LnsLifecycleRestoreOutcome>,
    /// Terminal compensation outcome after a failed requested restore.
    pub compensation_outcome: Option<crate::LnsLifecycleRestoreOutcome>,
    /// Final returned score.
    pub returned_score: EvaluatedScore,
    /// Final returned fingerprint when available.
    pub returned_fingerprint: Option<StateFingerprint>,
}
