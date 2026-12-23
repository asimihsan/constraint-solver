// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Reproducible machinery for the matched destroy-set selector study.

pub mod aggregate;
mod budget;
pub mod fixtures;
pub mod instrumentation;
pub mod manifest;
pub mod protocol;
pub mod publication;
pub mod reconnaissance;
pub mod report;
pub mod runner;
pub mod scheduling_headroom;
pub mod selector;
pub mod verification;

pub(crate) trait StudyBudget: constraint_solver_lns::Problem {
    fn phase_work_budget(
        &self,
        iterations: u64,
        destroy: usize,
    ) -> constraint_solver_lns::PhaseWorkBudget<Self::Work>;
}
