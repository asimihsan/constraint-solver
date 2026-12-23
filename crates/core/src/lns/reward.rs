// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Adaptive LNS operator reward accounting.

#[path = "reward/ledger.rs"]
mod ledger;
#[path = "reward/model.rs"]
mod model;
#[path = "reward/projection.rs"]
mod projection;

pub use ledger::OperatorRewardLedger;
pub use model::{
    OPERATOR_REWARD_EVENT_SCHEMA_VERSION, OperatorCreditAssignment, OperatorRewardConfig,
    OperatorRewardEvent, OperatorRewardEventValidationError, OperatorRewardJoinKeys,
    OperatorRewardObservation, OperatorRewardSummary, OperatorRewardTable, RewardAccountingScope,
    RewardClass, RewardEffort, RewardEventRetention, RewardObjectiveDelta, RewardPoints,
    RewardRate, RewardReaction, RewardSegment, RewardSegmentPolicy,
};
pub use projection::OperatorRewardProjectionError;
