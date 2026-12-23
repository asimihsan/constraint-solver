// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Lossless, serde-owned proposal terminal evidence.

#![expect(
    missing_docs,
    reason = "named wire fields follow the documented kernel terminal-facts vocabulary"
)]

use serde::{Deserialize, Serialize};

use crate::{ActionOrdinal, CandidateOrdinal, PhaseWorkOutcome, StateOrdinal};
#[path = "proposal_model/portfolio.rs"]
mod portfolio;
pub use portfolio::{
    DistinctPrivateBindingEvidence, OperatorSelectionErrorEvidence,
    OperatorSelectionRejectionEvidence, SelectedOperatorEvidence, SelectionCompositionEvidence,
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionFactsEvidence<A> {
    pub ordinal: ActionOrdinal,
    pub action: A,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationEdgeEvidence<L, R> {
    pub left: L,
    pub right: R,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", deny_unknown_fields)]
pub enum RelationEdgesErrorEvidence<L, R> {
    LeftOutsideDomain {
        edge_position: usize,
        endpoint: L,
    },
    RightOutsideDomain {
        edge_position: usize,
        endpoint: R,
    },
    Duplicate {
        left: L,
        right: R,
        first_position: usize,
        duplicate_position: usize,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationPrefixEvidence<Req, Real> {
    pub requested: Vec<Req>,
    pub realized: Vec<Real>,
    pub requested_to_realized: Vec<RelationEdgeEvidence<Req, Real>>,
}

/// Structural failure found while checking projected proposal facts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProposalEvidenceValidationError {
    /// A retained domain repeats an endpoint.
    DuplicateDomain,
    /// An edge endpoint is absent from its declared domain.
    EdgeOutsideDomain,
    /// An edge is repeated.
    DuplicateEdge,
    /// A changed value does not change.
    UnchangedValue,
    /// A changed value is repeated by decision atom.
    DuplicateChangedDecision,
    /// The retained diagnostic does not describe the malformed edge.
    CauseDoesNotMatchOperand,
}

/// A readable proposal value that can be checked without kernel authority.
pub trait ProposalEvidenceValidation {
    /// Validates domains, ordered edges, changed values, and retained causes.
    fn validate_proposal(&self) -> Result<(), ProposalEvidenceValidationError>;
}

impl ProposalEvidenceValidation for () {
    fn validate_proposal(&self) -> Result<(), ProposalEvidenceValidationError> {
        Ok(())
    }
}

fn has_duplicate<T: Eq>(values: &[T]) -> bool {
    values
        .iter()
        .enumerate()
        .any(|(position, value)| values[..position].contains(value))
}

fn validate_prefix<Req: Eq, Real: Eq>(
    prefix: &RelationPrefixEvidence<Req, Real>,
) -> Result<(), ProposalEvidenceValidationError> {
    if has_duplicate(&prefix.requested) || has_duplicate(&prefix.realized) {
        return Err(ProposalEvidenceValidationError::DuplicateDomain);
    }
    for (position, edge) in prefix.requested_to_realized.iter().enumerate() {
        if !prefix.requested.contains(&edge.left) || !prefix.realized.contains(&edge.right) {
            return Err(ProposalEvidenceValidationError::EdgeOutsideDomain);
        }
        if prefix.requested_to_realized[..position].contains(edge) {
            return Err(ProposalEvidenceValidationError::DuplicateEdge);
        }
    }
    Ok(())
}

fn cause_matches<L: Eq + Clone, R: Eq + Clone>(
    edges: &[RelationEdgeEvidence<L, R>],
    left_domain: &[L],
    right_domain: &[R],
    cause: &RelationEdgesErrorEvidence<L, R>,
) -> bool {
    match cause {
        RelationEdgesErrorEvidence::LeftOutsideDomain {
            edge_position,
            endpoint,
        } => edges
            .get(*edge_position)
            .is_some_and(|edge| &edge.left == endpoint && !left_domain.contains(endpoint)),
        RelationEdgesErrorEvidence::RightOutsideDomain {
            edge_position,
            endpoint,
        } => edges
            .get(*edge_position)
            .is_some_and(|edge| &edge.right == endpoint && !right_domain.contains(endpoint)),
        RelationEdgesErrorEvidence::Duplicate {
            left,
            right,
            first_position,
            duplicate_position,
        } => {
            *first_position < *duplicate_position
                && edges.get(*first_position)
                    == Some(&RelationEdgeEvidence {
                        left: (*left).clone(),
                        right: (*right).clone(),
                    })
                && edges.get(*duplicate_position)
                    == Some(&RelationEdgeEvidence {
                        left: (*left).clone(),
                        right: (*right).clone(),
                    })
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangedValueEvidence<D, V> {
    pub decision: D,
    pub before: V,
    pub after: V,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateRelationsEvidence<Req, Real, Dec, Val> {
    pub prefix: RelationPrefixEvidence<Req, Real>,
    pub changed: Vec<ChangedValueEvidence<Dec, Val>>,
    pub changed_to_realized: Vec<RelationEdgeEvidence<ChangedValueEvidence<Dec, Val>, Real>>,
}

impl<Req: Eq + Clone, Real: Eq + Clone, Dec: Eq + Clone, Val: Eq + Clone> ProposalEvidenceValidation
    for CandidateRelationsEvidence<Req, Real, Dec, Val>
{
    fn validate_proposal(&self) -> Result<(), ProposalEvidenceValidationError> {
        validate_prefix(&self.prefix)?;
        if has_duplicate(
            &self
                .changed
                .iter()
                .map(|value| &value.decision)
                .collect::<Vec<_>>(),
        ) {
            return Err(ProposalEvidenceValidationError::DuplicateChangedDecision);
        }
        if self.changed.iter().any(|value| value.before == value.after) {
            return Err(ProposalEvidenceValidationError::UnchangedValue);
        }
        for (position, edge) in self.changed_to_realized.iter().enumerate() {
            if !self.changed.contains(&edge.left) || !self.prefix.realized.contains(&edge.right) {
                return Err(ProposalEvidenceValidationError::EdgeOutsideDomain);
            }
            if self.changed_to_realized[..position].contains(edge) {
                return Err(ProposalEvidenceValidationError::DuplicateEdge);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateAttemptFactsEvidence<A, C> {
    pub action_ordinal: ActionOrdinal,
    pub action: A,
    pub candidate_ordinal: CandidateOrdinal,
    pub candidate: C,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefixErrorEvidence<Req, Real> {
    pub prefix: RelationPrefixEvidence<Req, Real>,
    pub cause: RelationEdgesErrorEvidence<Req, Real>,
}

impl<Req: Eq + Clone, Real: Eq + Clone> ProposalEvidenceValidation
    for PrefixErrorEvidence<Req, Real>
{
    fn validate_proposal(&self) -> Result<(), ProposalEvidenceValidationError> {
        if validate_prefix(&self.prefix).is_err()
            || !cause_matches(
                &self.prefix.requested_to_realized,
                &self.prefix.requested,
                &self.prefix.realized,
                &self.cause,
            )
        {
            return Err(ProposalEvidenceValidationError::CauseDoesNotMatchOperand);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompletionErrorEvidence<Req, Real, Dec, Val> {
    pub prefix: RelationPrefixEvidence<Req, Real>,
    pub changed: Vec<ChangedValueEvidence<Dec, Val>>,
    pub changed_to_realized: Vec<RelationEdgeEvidence<ChangedValueEvidence<Dec, Val>, Real>>,
    pub cause: RelationEdgesErrorEvidence<ChangedValueEvidence<Dec, Val>, Real>,
}

impl<Req: Eq + Clone, Real: Eq + Clone, Dec: Eq + Clone, Val: Eq + Clone> ProposalEvidenceValidation
    for CompletionErrorEvidence<Req, Real, Dec, Val>
{
    fn validate_proposal(&self) -> Result<(), ProposalEvidenceValidationError> {
        validate_prefix(&self.prefix)?;
        let facts = CandidateRelationsEvidence {
            prefix: self.prefix.clone(),
            changed: self.changed.clone(),
            changed_to_realized: self.changed_to_realized.clone(),
        };
        if facts.validate_proposal().is_ok()
            || !cause_matches(
                &self.changed_to_realized,
                &self.changed,
                &self.prefix.realized,
                &self.cause,
            )
        {
            return Err(ProposalEvidenceValidationError::CauseDoesNotMatchOperand);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", deny_unknown_fields)]
pub enum ProposalProgressEvidence<A, C, S, Req, Real, Dec, Val> {
    Unselected,
    Selected {
        action: ActionFactsEvidence<A>,
        requested: Vec<Req>,
    },
    Realized {
        action: ActionFactsEvidence<A>,
        relations: RelationPrefixEvidence<Req, Real>,
    },
    RepairConstructed {
        action: ActionFactsEvidence<A>,
        relations: RelationPrefixEvidence<Req, Real>,
    },
    Attempted {
        action: ActionFactsEvidence<A>,
        relations: RelationPrefixEvidence<Req, Real>,
        ordinal: CandidateOrdinal,
        evidence: C,
    },
    Materialized {
        attempted: CandidateAttemptFactsEvidence<A, C>,
        relations: CandidateRelationsEvidence<Req, Real, Dec, Val>,
        state_ordinal: StateOrdinal,
        state_key: S,
    },
    InvalidAction {
        action: ActionFactsEvidence<A>,
    },
    InvalidRequestedRelation {
        action: ActionFactsEvidence<A>,
        error: PrefixErrorEvidence<Req, Real>,
    },
    InvalidChangedRelation {
        action: ActionFactsEvidence<A>,
        ordinal: CandidateOrdinal,
        evidence: C,
        state_key: S,
        error: CompletionErrorEvidence<Req, Real, Dec, Val>,
    },
}

impl<A, C, S, Req: Eq + Clone, Real: Eq + Clone, Dec: Eq + Clone, Val: Eq + Clone>
    ProposalEvidenceValidation for ProposalProgressEvidence<A, C, S, Req, Real, Dec, Val>
{
    fn validate_proposal(&self) -> Result<(), ProposalEvidenceValidationError> {
        match self {
            Self::Unselected | Self::InvalidAction { .. } => Ok(()),
            Self::Selected { requested, .. } => {
                if has_duplicate(requested) {
                    Err(ProposalEvidenceValidationError::DuplicateDomain)
                } else {
                    Ok(())
                }
            }
            Self::Realized { relations, .. }
            | Self::RepairConstructed { relations, .. }
            | Self::Attempted { relations, .. } => validate_prefix(relations),
            Self::Materialized { relations, .. } => relations.validate_proposal(),
            Self::InvalidRequestedRelation { error, .. } => error.validate_proposal(),
            Self::InvalidChangedRelation { error, .. } => error.validate_proposal(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", deny_unknown_fields)]
pub enum PhaseAccountingErrorEvidence<A, U, F, P, C> {
    AllowanceMismatch {
        expected: A,
        reported: A,
    },
    InvalidUsed {
        allowance: A,
        used: U,
        cause: C,
    },
    FalseAllowanceExhaustion {
        remaining: A,
        reported: PhaseWorkOutcome<U, F, P>,
    },
    ExhaustedAllowanceHasOutcome {
        remaining: A,
        reported: PhaseWorkOutcome<U, F, P>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", deny_unknown_fields)]
pub enum WorkAccountingErrorEvidence<S, R, C, B, M, E, V> {
    Selection(S),
    Realization(R),
    RepairConstruction(C),
    Backend(B),
    Materialization(M),
    Evaluation(E),
    Validation(V),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", deny_unknown_fields)]
pub enum AccountingRejectionEvidence<S, R, C, B, M, E, V, Error, Remaining> {
    Selection {
        invalid: S,
        error: Error,
        remaining: Remaining,
    },
    Realization {
        selection: S,
        invalid: R,
        error: Error,
        remaining: Remaining,
    },
    RepairConstruction {
        selection: S,
        realization: R,
        invalid: C,
        error: Error,
        remaining: Remaining,
    },
    Backend {
        selection: S,
        realization: R,
        repair_construction: C,
        invalid: B,
        error: Error,
        remaining: Remaining,
    },
    Materialization {
        selection: S,
        realization: R,
        repair_construction: C,
        backend: B,
        invalid: M,
        error: Error,
        remaining: Remaining,
    },
    Evaluation {
        selection: S,
        realization: R,
        repair_construction: C,
        backend: B,
        materialization: M,
        invalid: E,
        error: Error,
        remaining: Remaining,
    },
    Validation {
        selection: S,
        realization: R,
        repair_construction: C,
        backend: B,
        materialization: M,
        evaluation: E,
        invalid: V,
        error: Error,
        remaining: Remaining,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", deny_unknown_fields)]
pub enum ExactProposalTerminalEvidence<
    Progress,
    Receipt,
    Rejection,
    Remaining,
    Composition,
    OperatorRejection,
> {
    Stopped {
        progress: Progress,
        receipt: Receipt,
        remaining: Remaining,
    },
    AccountingRejected {
        progress: Progress,
        rejection: Rejection,
    },
    SelectionCompositionRejected {
        progress: Progress,
        receipt: Receipt,
        remaining: Remaining,
        error: Composition,
    },
    OperatorSelectionRejected {
        progress: Progress,
        receipt: Receipt,
        remaining: Remaining,
        rejection: OperatorRejection,
    },
    OperatorSelectionAccountingRejected {
        progress: Progress,
        rejection: OperatorRejection,
        accounting: Rejection,
    },
}

impl<Progress, Receipt, Rejection, Remaining, Composition, OperatorRejection>
    ProposalEvidenceValidation
    for ExactProposalTerminalEvidence<
        Progress,
        Receipt,
        Rejection,
        Remaining,
        Composition,
        OperatorRejection,
    >
where
    Progress: ProposalEvidenceValidation,
{
    fn validate_proposal(&self) -> Result<(), ProposalEvidenceValidationError> {
        match self {
            Self::Stopped { progress, .. }
            | Self::AccountingRejected { progress, .. }
            | Self::SelectionCompositionRejected { progress, .. }
            | Self::OperatorSelectionRejected { progress, .. }
            | Self::OperatorSelectionAccountingRejected { progress, .. } => {
                progress.validate_proposal()
            }
        }
    }
}
