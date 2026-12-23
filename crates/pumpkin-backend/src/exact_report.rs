// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Report construction for the Pumpkin exact finite-domain backend.

#![allow(
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "rustfmt rewrites pub(in crate) to pub(crate), while plain pub would leak private-module helpers"
)]

use constraint_solver_core::{
    BackendEvidence, CpAssignment, CpModel, CpSolveReport, CpSolveStatus, EvaluationStatus,
};

pub(crate) fn terminal_report(
    model: &CpModel,
    status: CpSolveStatus,
    evidence: Vec<BackendEvidence>,
) -> CpSolveReport {
    let backend = crate::candidate_selection::BACKEND_SLOT;
    match status {
        CpSolveStatus::Infeasible => {
            CpSolveReport::infeasible(model.name.clone(), backend, None, evidence)
        }
        CpSolveStatus::Unknown => {
            CpSolveReport::unknown(model.name.clone(), backend, None, evidence)
        }
        CpSolveStatus::Unsupported { reason } => {
            CpSolveReport::unsupported(model.name.clone(), backend, reason, evidence)
        }
        CpSolveStatus::Optimal | CpSolveStatus::Feasible => CpSolveReport::unsupported(
            model.name.clone(),
            backend,
            "terminal report requires a solution",
            evidence,
        ),
    }
}

pub(crate) fn solved_report(
    model: &CpModel,
    status: CpSolveStatus,
    assignment: CpAssignment,
    evidence: Vec<BackendEvidence>,
) -> CpSolveReport {
    let score = match model.score_assignment(&assignment) {
        Ok(score) => score.evaluated(EvaluationStatus::ModelFeasible),
        Err(error) => return unsupported_report(model, error.to_string()),
    };
    match status {
        CpSolveStatus::Optimal => CpSolveReport::optimal(
            model.name.clone(),
            crate::candidate_selection::BACKEND_SLOT,
            assignment,
            score,
            None,
            evidence,
        ),
        CpSolveStatus::Feasible => CpSolveReport::feasible(
            model.name.clone(),
            crate::candidate_selection::BACKEND_SLOT,
            assignment,
            score,
            None,
            evidence,
        ),
        CpSolveStatus::Infeasible | CpSolveStatus::Unknown | CpSolveStatus::Unsupported { .. } => {
            CpSolveReport::unsupported(
                model.name.clone(),
                crate::candidate_selection::BACKEND_SLOT,
                "solution report requires an optimal or feasible status",
                evidence,
            )
        }
    }
}

pub(crate) fn unsupported_report(model: &CpModel, reason: String) -> CpSolveReport {
    CpSolveReport::unsupported(
        model.name.clone(),
        crate::candidate_selection::BACKEND_SLOT,
        reason,
        Vec::new(),
    )
}
