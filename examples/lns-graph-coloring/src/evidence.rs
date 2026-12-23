// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Engine-owned graph-colouring evidence projection.
//!
//! The graph-colouring proof uses the same recorder adapter as a product
//! integration. It deliberately keeps the candidate and action values
//! readable instead of introducing a second wire model for a test.

use constraint_solver_lns_evidence::{
    CandidateRelationsEvidence, DefaultKernelEvidenceProjection, EventRecorder, EvidenceValue,
    KernelEvidenceProblem, KernelLifecycleWork, PhaseFailureEvidence,
};

use crate::{ColourConfiguration, GraphColouring, GraphColouringCandidate};

impl EvidenceValue for GraphColouringCandidate {
    type Evidence = Self;

    fn to_evidence(&self) -> Self::Evidence {
        self.clone()
    }
}

impl KernelEvidenceProblem for GraphColouring {
    type Projection = DefaultKernelEvidenceProjection;
}

/// Readable evidence emitted by a graph-colouring engine run.
pub type GraphRunEvidence = constraint_solver_lns_evidence::RunEvidenceV2<
    ColourConfiguration,
    crate::GraphColouringInventory,
    constraint_solver_lns::DeclaredAction,
    GraphColouringCandidate,
    Vec<crate::Colour>,
    constraint_solver_lns::NoQuality,
    crate::GraphColouringValidationError,
    KernelLifecycleWork<GraphColouring>,
    PhaseFailureEvidence,
    CandidateRelationsEvidence<usize, usize, usize, crate::Colour>,
    constraint_solver_lns::ConflictEvaluation<constraint_solver_lns::NoQuality>,
>;

/// Engine-owned recorder for [`GraphRunEvidence`].
pub type GraphEvidenceRecorder = EventRecorder<
    ColourConfiguration,
    crate::GraphColouringInventory,
    constraint_solver_lns::DeclaredAction,
    GraphColouringCandidate,
    Vec<crate::Colour>,
    constraint_solver_lns::NoQuality,
    crate::GraphColouringValidationError,
    PhaseFailureEvidence,
    KernelLifecycleWork<GraphColouring>,
    CandidateRelationsEvidence<usize, usize, usize, crate::Colour>,
    constraint_solver_lns::ConflictEvaluation<constraint_solver_lns::NoQuality>,
>;
