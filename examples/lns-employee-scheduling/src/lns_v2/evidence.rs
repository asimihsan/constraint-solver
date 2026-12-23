// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Engine-origin evidence projection for the scheduling walkthrough.
//!
//! The schedule's allowances and used values are intentionally retained as
//! their heterogeneous domain types. This projection is useful for the
//! structural analyzer and for a later schedule-specific replay policy; it
//! does not pretend that a scalar counted-work policy can validate them.

use constraint_solver_lns_evidence::{
    CandidateRelationsEvidence, DefaultKernelEvidenceProjection, EventRecorder, EvidenceValue,
    KernelEvidenceProblem, KernelLifecycleWork,
};

use super::problem::{
    ScheduleCandidate, ScheduleCell, ScheduleProblem, ScheduleRealizationError, ScheduleRequest,
    ScheduleValidationError,
};
use super::work::{
    ScheduleAllowance, ScheduleEvaluationAllowance, ScheduleEvaluationUsed, SchedulePhaseFailure,
    SchedulePrecondition, ScheduleSelectionArbitrationUsed, ScheduleSelectionCompositionCause,
    ScheduleUsed, ScheduleValidationAllowance, ScheduleValidationUsed,
};
use crate::{ScheduleQuality, Shift};

macro_rules! identity_evidence {
    ($($type:ty),+ $(,)?) => {
        $(impl EvidenceValue for $type {
            type Evidence = Self;

            fn to_evidence(&self) -> Self::Evidence {
                self.clone()
            }
        })+
    };
}

identity_evidence!(
    ScheduleRequest,
    ScheduleCandidate,
    ScheduleCell,
    Shift,
    ScheduleRealizationError,
    ScheduleValidationError,
    SchedulePhaseFailure,
    SchedulePrecondition,
    ScheduleAllowance,
    ScheduleUsed,
    ScheduleEvaluationAllowance,
    ScheduleEvaluationUsed,
    ScheduleValidationAllowance,
    ScheduleValidationUsed,
    ScheduleSelectionArbitrationUsed,
    ScheduleSelectionCompositionCause,
    ScheduleQuality,
);

impl KernelEvidenceProblem for ScheduleProblem {
    type Projection = DefaultKernelEvidenceProjection;
}

/// Engine-origin readable evidence for one scheduling run.
pub type ScheduleRunEvidence = constraint_solver_lns_evidence::RunEvidenceV2<
    (),
    super::problem::ScheduleInventory,
    ScheduleRequest,
    ScheduleCandidate,
    Vec<Shift>,
    ScheduleQuality,
    ScheduleRealizationError,
    KernelLifecycleWork<ScheduleProblem>,
    ScheduleValidationError,
    CandidateRelationsEvidence<
        ScheduleRequest,
        super::problem::ScheduleCell,
        super::problem::ScheduleCell,
        Shift,
    >,
    constraint_solver_lns::ConflictEvaluation<ScheduleQuality>,
>;

/// Engine-owned recorder for [`ScheduleRunEvidence`].
pub type ScheduleEvidenceRecorder = EventRecorder<
    (),
    super::problem::ScheduleInventory,
    ScheduleRequest,
    ScheduleCandidate,
    Vec<Shift>,
    ScheduleQuality,
    ScheduleRealizationError,
    ScheduleValidationError,
    KernelLifecycleWork<ScheduleProblem>,
    CandidateRelationsEvidence<
        ScheduleRequest,
        super::problem::ScheduleCell,
        super::problem::ScheduleCell,
        Shift,
    >,
    constraint_solver_lns::ConflictEvaluation<ScheduleQuality>,
>;
