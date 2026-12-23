// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Schema-bound objective deltas used by reward evidence.

/// Reward evidence uses the same checked, versioned delta contract as LNS feedback.
pub type RewardObjectiveDelta = crate::ScoreDelta;
