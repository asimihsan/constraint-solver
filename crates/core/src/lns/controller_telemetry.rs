// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Controller-ready state/action/reward telemetry.
//!
//! These records prepare deterministic LNS runs for future bandit, UCB, or
//! learned operator-control adapters. They are projection data only: this
//! module does not execute, train, promote, or call a controller policy.

#[path = "controller_telemetry/model.rs"]
mod model;
#[path = "controller_telemetry/projection.rs"]
mod projection;

pub use model::{
    CONTROLLER_FEATURE_SCHEMA_VERSION, ControllerActionRecord, ControllerDecisionEvidence,
    ControllerEffort, ControllerObservation, ControllerObservationError,
    ControllerObservationInput, ControllerPolicyIdentity, ControllerPolicyKind,
    ControllerReplayMetadata, OperatorControlState, OperatorReward,
};
