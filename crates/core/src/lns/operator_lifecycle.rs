// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Generic caller-defined operator lifecycle contracts.

#[path = "operator_lifecycle/refinement.rs"]
mod refinement;

pub(in crate::lns) use refinement::ProposalRefinementRuntime;
pub(in crate::lns) use refinement::refinement_work_identity;
pub use refinement::{
    ConvergentRefinementAlias, OperatorCandidateDraft, OperatorWorkContext, OperatorWorkEvidence,
    ProposalRefinementBinding, ProposalRefinementExecutionError,
    ProposalRefinementInvocationFailure, ProposalRefinementPreflightError, ProposalRefinementVisit,
    ProposalRefiner, ProposalRefinerError, ProposalRefinerRegistry, RefinedProposalCandidate,
    RefinedProposalCandidates, RefinementCandidatePath,
};
