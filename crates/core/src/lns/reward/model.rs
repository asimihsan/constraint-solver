// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed ALNS reward-ledger records.

#[path = "model/credit.rs"]
mod credit;
#[path = "model/event.rs"]
mod event;
#[path = "model/value.rs"]
mod value;

pub use credit::OperatorCreditAssignment;
pub use event::{
    OPERATOR_REWARD_EVENT_SCHEMA_VERSION, OperatorRewardConfig, OperatorRewardEvent,
    OperatorRewardEventValidationError, OperatorRewardJoinKeys, OperatorRewardObservation,
    OperatorRewardSummary, RewardEventRetention,
};
pub(super) use event::{RewardEventIdentity, reward_event_id};
pub use value::{
    OperatorRewardTable, RewardAccountingScope, RewardClass, RewardEffort, RewardObjectiveDelta,
    RewardPoints, RewardRate, RewardReaction, RewardSegment, RewardSegmentPolicy,
};
