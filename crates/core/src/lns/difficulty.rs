// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic neighborhood size and destroy-severity control.

#[path = "difficulty/controller.rs"]
mod controller;
#[path = "difficulty/model.rs"]
mod model;

pub use controller::NeighborhoodDifficultyController;
pub use model::{
    DestroySeverity, DestroySeverityPolicy, DifficultyAdjustmentPriority,
    DifficultyAdjustmentReason, DifficultyDirection, NeighborhoodDifficultyDecision,
    NeighborhoodSizeEvidence, NeighborhoodSizePolicy, SearchStagnationSignal, SeverityDecision,
    SizeDecision, TargetSolvedRateBand,
};
