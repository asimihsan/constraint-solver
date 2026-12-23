// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Reusable command helpers for profiling binaries.

pub mod candidate_profile;
pub mod candidate_replay;
#[cfg(all(feature = "candidate-search-study", not(target_arch = "wasm32")))]
pub mod candidate_search_study;
pub mod profile_workload;
