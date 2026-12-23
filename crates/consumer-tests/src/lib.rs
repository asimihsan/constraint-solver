// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Downstream-consumer integration harnesses for `constraint-solver`.
//!
//! This crate intentionally depends on `constraint-solver-core` through the
//! public workspace dependency, with optional features enabled as a caller would
//! enable them. Tests here should feel like small application code, not core
//! module unit tests.
