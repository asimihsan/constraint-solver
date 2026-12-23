// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Closed execution failures and truthful post-invocation evidence.

use thiserror::Error;

use super::super::ProposalRefinementVisit;

/// Closed failure that prevents publishing an affected refinement layer.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum ProposalRefinementExecutionError {
    /// A validated binding was presented to a different runtime registry.
    #[error("proposal-refinement binding does not match runtime registry at slot {schedule_slot}")]
    RegistryBindingMismatch {
        /// Zero-based configured layer slot.
        schedule_slot: u64,
    },
    /// Solver orchestration constructed a visit for a different input or layer.
    #[error("proposal-refinement work context does not match slot {schedule_slot} input")]
    WorkContextMismatch {
        /// Zero-based configured layer slot.
        schedule_slot: u64,
    },
    /// Final normalized ordering could not be represented by a portable rank.
    #[error("proposal-refinement rank operands {operands:?} exceed the portable range")]
    CandidateRankOutOfRange {
        /// Exact source offset, rank increment, and maximum in fixed-width form.
        operands: crate::PortableRankOverflowOperands,
        /// Exact invocation history through final rank assignment.
        visits: Vec<ProposalRefinementVisit>,
    },
    /// An invocation ran, then failed validation before publishing candidates.
    #[error("proposal refiner invocation failed: {failure}")]
    PostInvocation {
        /// Typed reason candidates were rejected.
        failure: ProposalRefinementInvocationFailure,
        /// Exact invocation history through the failed call.
        visits: Vec<ProposalRefinementVisit>,
    },
    /// Configured failure policy terminated the run.
    #[error("proposal refiner {operator_id} requested termination after {outcome}")]
    Terminated {
        /// Stable configured refiner identity.
        operator_id: crate::LnsOperatorId,
        /// Stable outcome category.
        outcome: &'static str,
        /// Exact invocation history through the terminal trigger.
        visits: Vec<ProposalRefinementVisit>,
    },
}

/// Typed validation failure observed after a refiner invocation returned.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum ProposalRefinementInvocationFailure {
    /// Returned drafts exceeded the configured retained-output maximum.
    #[error("{operator_id} returned {actual} drafts; maximum is {maximum}")]
    OutputLimitExceeded {
        /// Stable configured refiner identity.
        operator_id: crate::LnsOperatorId,
        /// Returned draft count.
        actual: u64,
        /// Inclusive configured maximum.
        maximum: u64,
    },
    /// A draft attempted to assign outside the inherited repair scope.
    #[error("{operator_id} produced {ignored_count} out-of-scope assignments")]
    ScopeViolation {
        /// Stable configured refiner identity.
        operator_id: crate::LnsOperatorId,
        /// Assignments rejected during re-scoping.
        ignored_count: usize,
    },
    /// Draft accounting was malformed or exceeded its reservation.
    #[error("{operator_id} violated draft accounting: {source}")]
    DraftAccounting {
        /// Stable configured refiner identity.
        operator_id: crate::LnsOperatorId,
        /// Exact checked-meter failure.
        source: crate::DraftAttemptMeterError,
    },
    /// Caller-owned domain evidence was invalid before candidate publication.
    #[error("{operator_id} returned invalid domain evidence")]
    MalformedDomainEvidence {
        /// Stable configured refiner identity.
        operator_id: crate::LnsOperatorId,
    },
    /// A platform-sized occurrence cannot be represented canonically.
    #[error("proposal-refinement occurrence exceeds canonical u64 identity")]
    IdentityIntegerOverflow,
}

impl ProposalRefinementExecutionError {
    pub(crate) fn invocation_visits(&self) -> Option<&[ProposalRefinementVisit]> {
        match self {
            Self::CandidateRankOutOfRange { visits, .. }
            | Self::PostInvocation { visits, .. }
            | Self::Terminated { visits, .. } => Some(visits),
            Self::RegistryBindingMismatch { .. } | Self::WorkContextMismatch { .. } => None,
        }
    }

    pub(super) const fn invocation_visits_mut(
        &mut self,
    ) -> Option<&mut Vec<ProposalRefinementVisit>> {
        match self {
            Self::CandidateRankOutOfRange { visits, .. }
            | Self::PostInvocation { visits, .. }
            | Self::Terminated { visits, .. } => Some(visits),
            Self::RegistryBindingMismatch { .. } | Self::WorkContextMismatch { .. } => None,
        }
    }
}

pub(super) fn post_invocation_error(
    failure: ProposalRefinementInvocationFailure,
    id: crate::OperatorVisitId,
    parent: crate::OperatorVisitParent,
    work: super::super::super::OperatorWorkEvidence,
) -> ProposalRefinementExecutionError {
    let code = match &failure {
        ProposalRefinementInvocationFailure::ScopeViolation { .. } => {
            crate::OperatorVisitFailureCode::ScopeViolation
        }
        ProposalRefinementInvocationFailure::OutputLimitExceeded { .. } => {
            crate::OperatorVisitFailureCode::BoundExceeded
        }
        ProposalRefinementInvocationFailure::DraftAccounting { .. }
        | ProposalRefinementInvocationFailure::MalformedDomainEvidence { .. }
        | ProposalRefinementInvocationFailure::IdentityIntegerOverflow => {
            crate::OperatorVisitFailureCode::MalformedOutput
        }
    };
    ProposalRefinementExecutionError::PostInvocation {
        failure,
        visits: vec![ProposalRefinementVisit {
            id,
            parent,
            outcome: crate::OperatorVisitOutcome::Failed { code },
            disposition: crate::RefinementVisitDisposition::Drop,
            domain_evidence: Vec::new(),
            realized_outputs: Vec::new(),
            unchanged_outputs: Vec::new(),
            work,
        }],
    }
}
