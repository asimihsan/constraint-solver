// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Mutable score and acceptance state threaded through candidate evaluation.

use crate::{EvaluatedScore, MultiLevelAcceptancePolicyState, MultiLevelAcceptanceThresholds};

use crate::lns::memory::LnsMemoryState;

pub(in crate::lns) struct CandidateScores<'scores> {
    pub current: &'scores mut EvaluatedScore,
    pub best: &'scores mut EvaluatedScore,
    pub acceptance: &'scores mut MultiLevelAcceptancePolicyState,
    pub memory: &'scores mut LnsMemoryState,
    pub accepted_count: &'scores mut u64,
    pub rejected_count: &'scores mut u64,
    pub acceptance_thresholds: Option<&'scores MultiLevelAcceptanceThresholds>,
}
