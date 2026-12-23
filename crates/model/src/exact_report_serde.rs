// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Deserializer};

use super::{
    BackendEvidence, BackendSlot, CpAssignment, CpSolveReport, CpSolveStatus, EvaluatedScore,
};

#[derive(Deserialize)]
struct CpSolveReportWire {
    model: String,
    backend: BackendSlot,
    status: CpSolveStatus,
    assignment: Option<CpAssignment>,
    score: Option<EvaluatedScore>,
    assignments_visited: Option<u64>,
    evidence: Vec<BackendEvidence>,
}

impl<'de> Deserialize<'de> for CpSolveReport {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = CpSolveReportWire::deserialize(deserializer)?;
        validate_wire(&wire).map_err(serde::de::Error::custom)?;
        Ok(Self::from_parts(
            wire.model,
            wire.backend,
            wire.status,
            wire.assignment,
            wire.score,
            wire.assignments_visited,
            wire.evidence,
        ))
    }
}

fn validate_wire(wire: &CpSolveReportWire) -> Result<(), &'static str> {
    let mut visits = VisitEvidence::Absent;
    for item in &wire.evidence {
        match item {
            BackendEvidence::CapabilityClaim { backend, .. }
            | BackendEvidence::AssignmentsVisited { backend, .. }
            | BackendEvidence::AssignmentsVisitedUnavailable { backend }
            | BackendEvidence::EncodingMetric { backend, .. }
            | BackendEvidence::CandidateSelectionProblemShape { backend, .. }
            | BackendEvidence::CandidateSelectionPoolRequest { backend, .. }
            | BackendEvidence::CandidateSelectionSearchTermination { backend, .. }
            | BackendEvidence::CandidateSelectionRetainedContradiction { backend, .. }
            | BackendEvidence::CandidateSelectionSearchWork { backend, .. }
            | BackendEvidence::CandidateSelectionSearchWorkNotStarted { backend }
            | BackendEvidence::CandidateSelectionSearchWorkUnavailable { backend }
            | BackendEvidence::CandidateSelectionBackendFailureCause { backend, .. }
            | BackendEvidence::CandidateSelectionTerminalCause { backend, .. }
            | BackendEvidence::CandidateSelectionDomainWidth { backend, .. }
            | BackendEvidence::ObjectivePresence { backend, .. }
            | BackendEvidence::EncodingKind { backend, .. }
            | BackendEvidence::CandidateSelectionCanonicalization { backend, .. }
            | BackendEvidence::ObjectiveWeightQuantization { backend, .. }
            | BackendEvidence::BackendDiagnostic { backend, .. } => {
                if *backend != wire.backend {
                    return Err("backend evidence does not match report backend");
                }
            }
            BackendEvidence::SolveBudget { .. } | BackendEvidence::SolveBudgetScope { .. } => {}
        }
        match item {
            BackendEvidence::AssignmentsVisited { count, .. } => {
                if !matches!(visits, VisitEvidence::Absent) {
                    return Err("duplicate assignment-visit evidence");
                }
                visits = VisitEvidence::Available(*count);
            }
            BackendEvidence::AssignmentsVisitedUnavailable { .. } => {
                if !matches!(visits, VisitEvidence::Absent) {
                    return Err("duplicate assignment-visit evidence");
                }
                visits = VisitEvidence::Unavailable;
            }
            BackendEvidence::CapabilityClaim { .. }
            | BackendEvidence::SolveBudget { .. }
            | BackendEvidence::SolveBudgetScope { .. }
            | BackendEvidence::EncodingMetric { .. }
            | BackendEvidence::CandidateSelectionProblemShape { .. }
            | BackendEvidence::CandidateSelectionPoolRequest { .. }
            | BackendEvidence::CandidateSelectionSearchTermination { .. }
            | BackendEvidence::CandidateSelectionRetainedContradiction { .. }
            | BackendEvidence::CandidateSelectionSearchWork { .. }
            | BackendEvidence::CandidateSelectionSearchWorkNotStarted { .. }
            | BackendEvidence::CandidateSelectionSearchWorkUnavailable { .. }
            | BackendEvidence::CandidateSelectionBackendFailureCause { .. }
            | BackendEvidence::CandidateSelectionTerminalCause { .. }
            | BackendEvidence::CandidateSelectionDomainWidth { .. }
            | BackendEvidence::ObjectivePresence { .. }
            | BackendEvidence::EncodingKind { .. }
            | BackendEvidence::CandidateSelectionCanonicalization { .. }
            | BackendEvidence::ObjectiveWeightQuantization { .. }
            | BackendEvidence::BackendDiagnostic { .. } => {}
        }
    }
    match visits {
        VisitEvidence::Available(value) if wire.assignments_visited != Some(value) => {
            return Err("assignment count does not match evidence");
        }
        VisitEvidence::Unavailable if wire.assignments_visited.is_some() => {
            return Err("unavailable assignment evidence has a count");
        }
        VisitEvidence::Absent if wire.assignments_visited.is_some() => {
            return Err("assignment count lacks evidence");
        }
        VisitEvidence::Available(_) | VisitEvidence::Unavailable | VisitEvidence::Absent => {}
    }
    let has_solution = match (&wire.assignment, &wire.score) {
        (Some(_), Some(_)) => true,
        (None, None) => false,
        (Some(_), None) | (None, Some(_)) => {
            return Err("assignment and score must be present together");
        }
    };
    match wire.status {
        CpSolveStatus::Optimal | CpSolveStatus::Feasible if !has_solution => {
            Err("successful status requires assignment and score")
        }
        CpSolveStatus::Infeasible | CpSolveStatus::Unknown | CpSolveStatus::Unsupported { .. }
            if has_solution =>
        {
            Err("non-success status cannot carry assignment and score")
        }
        CpSolveStatus::Optimal
        | CpSolveStatus::Feasible
        | CpSolveStatus::Infeasible
        | CpSolveStatus::Unknown
        | CpSolveStatus::Unsupported { .. } => Ok(()),
    }
}

#[derive(Clone, Copy)]
enum VisitEvidence {
    Absent,
    Available(u64),
    Unavailable,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BackendTarget;

    fn unsupported() -> CpSolveReport {
        let backend = BackendSlot::new(0);
        CpSolveReport::unsupported(
            "serde",
            backend,
            "fixture",
            vec![BackendEvidence::CapabilityClaim {
                backend,
                target: BackendTarget::FiniteDomainCp,
            }],
        )
    }

    #[test]
    fn rejects_outer_backend_mutation() {
        let mut value = serde_json::to_value(unsupported()).expect("report serializes");
        value["backend"] = serde_json::json!(1_u32);
        serde_json::from_value::<CpSolveReport>(value).unwrap_err();
    }

    #[test]
    fn rejects_assignment_count_without_evidence() {
        let mut value = serde_json::to_value(unsupported()).expect("report serializes");
        value["assignments_visited"] = serde_json::json!(1_u64);
        serde_json::from_value::<CpSolveReport>(value).unwrap_err();
    }
}
