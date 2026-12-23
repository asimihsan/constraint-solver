// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Operator reward-segment evidence.

use serde::{Deserialize, Serialize};

use crate::RewardSegment;

/// Current reward segment evidence for one operator action.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorSegmentEvidence {
    /// Segment index.
    pub index: u64,
    /// Number of reward events accumulated in this segment.
    pub event_count: u64,
    /// Quality reward accumulated in this segment.
    pub quality_reward_sum: i64,
    /// Reliability reward accumulated in this segment.
    pub reliability_reward_sum: i64,
}

impl From<RewardSegment> for OperatorSegmentEvidence {
    fn from(segment: RewardSegment) -> Self {
        Self {
            index: segment.index,
            event_count: segment.event_count,
            quality_reward_sum: segment.quality_reward_sum,
            reliability_reward_sum: segment.reliability_reward_sum,
        }
    }
}

/// One adaptive weight update caused by a completed reward segment.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorRewardReaction {
    /// Segment that triggered the update.
    pub segment: OperatorSegmentEvidence,
    /// Previous adaptive weight.
    pub previous_weight: u32,
    /// Weight after decay and reward application.
    pub next_weight: u32,
    /// Combined reward after quality/reliability importance is applied.
    pub combined_reward: i64,
    /// Decay factor used for this update.
    pub decay_per_mille: u16,
}
