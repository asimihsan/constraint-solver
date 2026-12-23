// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed controller observation records.

#[path = "model/observation.rs"]
mod observation;
#[path = "model/types.rs"]
mod types;

pub use observation::{ControllerObservation, ControllerObservationInput};
pub use types::{
    CONTROLLER_FEATURE_SCHEMA_VERSION, ControllerActionRecord, ControllerDecisionEvidence,
    ControllerEffort, ControllerObservationError, ControllerPolicyIdentity, ControllerPolicyKind,
    ControllerReplayMetadata, OperatorControlState, OperatorReward,
};
