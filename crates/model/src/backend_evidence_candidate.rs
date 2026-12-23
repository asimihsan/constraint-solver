// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-selection common-evidence classification.

use crate::{
    BackendEvidence, BackendSlot, CandidateSelectionAssignmentsDisposition,
    CandidateSelectionPoolRequest, CandidateSelectionProblemShape,
    CandidateSelectionRetainedContradiction, CandidateSelectionSearchWorkDisposition,
    CandidateSelectionTerminationDisposition, CpSolveBudget, SolveBudgetScope,
};

#[expect(
    clippy::redundant_pub_crate,
    reason = "the private module reexports this enum to its crate-level evidence parser"
)]
pub(crate) enum CandidateSelectionCommonEvidenceField<'evidence> {
    Budget(CpSolveBudget),
    BudgetScope(SolveBudgetScope),
    Assignments {
        backend: BackendSlot,
        disposition: CandidateSelectionAssignmentsDisposition,
    },
    ProblemShape {
        backend: BackendSlot,
        shape: &'evidence CandidateSelectionProblemShape,
    },
    PoolRequest {
        backend: BackendSlot,
        request: CandidateSelectionPoolRequest,
    },
    Termination {
        backend: BackendSlot,
        disposition: &'evidence CandidateSelectionTerminationDisposition,
    },
    RetainedContradiction {
        backend: BackendSlot,
        retained: &'evidence CandidateSelectionRetainedContradiction,
    },
    SearchWork {
        backend: BackendSlot,
        disposition: Box<CandidateSelectionSearchWorkDisposition>,
    },
}

#[expect(
    clippy::multiple_inherent_impl,
    reason = "candidate common-field classification is isolated from general evidence methods"
)]
impl BackendEvidence {
    /// Returns whether this value belongs to the mandatory candidate-selection envelope.
    #[must_use]
    pub const fn is_candidate_selection_common(&self) -> bool {
        matches!(
            self,
            Self::SolveBudget { .. }
                | Self::SolveBudgetScope { .. }
                | Self::AssignmentsVisited { .. }
                | Self::AssignmentsVisitedUnavailable { .. }
                | Self::CandidateSelectionProblemShape { .. }
                | Self::CandidateSelectionPoolRequest { .. }
                | Self::CandidateSelectionSearchTermination { .. }
                | Self::CandidateSelectionRetainedContradiction { .. }
                | Self::CandidateSelectionSearchWork { .. }
                | Self::CandidateSelectionSearchWorkNotStarted { .. }
                | Self::CandidateSelectionSearchWorkUnavailable { .. }
        )
    }

    pub(crate) fn candidate_selection_common_field(
        &self,
    ) -> Option<CandidateSelectionCommonEvidenceField<'_>> {
        match self {
            Self::SolveBudget { budget } => {
                Some(CandidateSelectionCommonEvidenceField::Budget(*budget))
            }
            Self::SolveBudgetScope { scope } => {
                Some(CandidateSelectionCommonEvidenceField::BudgetScope(*scope))
            }
            Self::AssignmentsVisited { backend, count } => {
                Some(CandidateSelectionCommonEvidenceField::Assignments {
                    backend: *backend,
                    disposition: CandidateSelectionAssignmentsDisposition::Available(*count),
                })
            }
            Self::AssignmentsVisitedUnavailable { backend } => {
                Some(CandidateSelectionCommonEvidenceField::Assignments {
                    backend: *backend,
                    disposition: CandidateSelectionAssignmentsDisposition::Unavailable,
                })
            }
            Self::CandidateSelectionProblemShape { backend, shape } => {
                Some(CandidateSelectionCommonEvidenceField::ProblemShape {
                    backend: *backend,
                    shape,
                })
            }
            Self::CandidateSelectionPoolRequest { backend, request } => {
                Some(CandidateSelectionCommonEvidenceField::PoolRequest {
                    backend: *backend,
                    request: *request,
                })
            }
            Self::CandidateSelectionSearchTermination {
                backend,
                disposition,
            } => Some(CandidateSelectionCommonEvidenceField::Termination {
                backend: *backend,
                disposition,
            }),
            Self::CandidateSelectionRetainedContradiction { backend, retained } => Some(
                CandidateSelectionCommonEvidenceField::RetainedContradiction {
                    backend: *backend,
                    retained,
                },
            ),
            Self::CandidateSelectionSearchWork { backend, work } => {
                Some(CandidateSelectionCommonEvidenceField::SearchWork {
                    backend: *backend,
                    disposition: Box::new(CandidateSelectionSearchWorkDisposition::Completed(
                        Box::new(*work),
                    )),
                })
            }
            Self::CandidateSelectionSearchWorkNotStarted { backend } => {
                Some(CandidateSelectionCommonEvidenceField::SearchWork {
                    backend: *backend,
                    disposition: Box::new(CandidateSelectionSearchWorkDisposition::NotStarted),
                })
            }
            Self::CandidateSelectionSearchWorkUnavailable { backend } => {
                Some(CandidateSelectionCommonEvidenceField::SearchWork {
                    backend: *backend,
                    disposition: Box::new(
                        CandidateSelectionSearchWorkDisposition::CompletedWithoutCounters,
                    ),
                })
            }
            Self::CapabilityClaim { .. }
            | Self::EncodingMetric { .. }
            | Self::CandidateSelectionBackendFailureCause { .. }
            | Self::CandidateSelectionTerminalCause { .. }
            | Self::CandidateSelectionDomainWidth { .. }
            | Self::ObjectivePresence { .. }
            | Self::EncodingKind { .. }
            | Self::CandidateSelectionCanonicalization { .. }
            | Self::ObjectiveWeightQuantization { .. }
            | Self::BackendDiagnostic { .. } => None,
        }
    }
}
