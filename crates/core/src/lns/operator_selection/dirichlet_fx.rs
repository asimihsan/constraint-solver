// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The frozen `I64F64` fixed-point kernel backing the `dirichlet-ts/v1` sampler.
//!
//! The kernel itself lives in [`constraint_solver_fixed_point`]; this module
//! re-exports the surface the sampler uses so the rest of `operator_selection`
//! keeps a single import site.
//!
//! The freeze did not move with the code. The raw bit encodings, the `ln`
//! kernel, and its constants remain contract for `dirichlet-ts/v1`: any change
//! to an output value bumps the scheme label instead of mutating in place, so
//! native and browser-wasm targets always produce identical bits. The
//! known-answer tests in `crates/core/tests/lns_dirichlet_ts_*` are the guard
//! for that property, and they guard the shared crate through this re-export.

pub(super) use constraint_solver_fixed_point::sampler_constants::{C0331_RAW_F64, THIRD_RAW_F64};
pub(super) use constraint_solver_fixed_point::{Fx, ONE_RAW, rational_cmp};
