// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Failure-explanation feedback plumbing.

use super::{
    FailureExplanation, LnsBuiltRepairStatus, LnsIterationReport, LnsRepairStatus,
    orchestrator::LnsProblem,
};

const BACKEND_CORE_EXPLANATION_LIMIT: usize = 32;

pub(super) fn attach_failure_explanation<P: LnsProblem>(
    problem: &P,
    report: &mut LnsIterationReport,
) {
    if matches!(
        report.repair_status,
        LnsRepairStatus::Built {
            outcome: LnsBuiltRepairStatus::Repaired,
            ..
        }
    ) {
        return;
    }
    report.failure_explanation = problem
        .explain_repair_failure(
            &report.neighborhood,
            &report.repair_status,
            &report.backend_evidence,
        )
        .or_else(|| backend_core_explanation(&report.repair_status));
}

fn backend_core_explanation(status: &LnsRepairStatus) -> Option<FailureExplanation> {
    match status {
        LnsRepairStatus::Built {
            outcome: LnsBuiltRepairStatus::Infeasible { core },
            ..
        } => FailureExplanation::from_limited_infeasible_core(
            core.as_slice(),
            BACKEND_CORE_EXPLANATION_LIMIT,
        ),
        LnsRepairStatus::Built { .. } | LnsRepairStatus::BuildFailed { .. } => None,
    }
}
