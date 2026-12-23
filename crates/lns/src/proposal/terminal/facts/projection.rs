// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Consuming projections from live proposal authority into owned evidence.

use crate::relation::{
    CandidateRelationsCompletionError, CandidateRelationsPrefix, CandidateRelationsPrefixError,
};
use crate::search::{CandidateFacts, Problem};
use crate::work::{LivePhaseStop, PhaseWorkRemaining};

use super::super::super::{ActionCapability, ProposalRoot};

#[path = "projection/clone.rs"]
mod clone;
use super::{
    ActionFacts, CompletionErrorFacts, PrefixErrorFacts, ProposalProgressFacts,
    ProposalTerminalFacts, RelationPrefixFacts,
};

/// Copies the owned action payload while consuming its borrowed capability.
pub(in super::super) fn action_facts<P: Problem>(
    action: ActionCapability<'_, P>,
) -> ActionFacts<P> {
    ActionFacts {
        action_ordinal: action.ordinal,
        action: action.evidence.clone(),
    }
}

/// Consumes a live relation prefix into its lifetime-free counterpart.
pub(in super::super) fn prefix_facts<Req: Eq + Clone, Real: Eq + Clone>(
    prefix: CandidateRelationsPrefix<Req, Real>,
) -> RelationPrefixFacts<Req, Real> {
    let (requested, realized, requested_to_realized) = prefix.into_parts();
    RelationPrefixFacts {
        requested,
        realized,
        requested_to_realized,
    }
}

pub(in super::super) fn from_prefix_error<Req, Real>(
    error: CandidateRelationsPrefixError<Req, Real>,
) -> PrefixErrorFacts<Req, Real> {
    match error {
        CandidateRelationsPrefixError::RequestedRelation {
            requested,
            realized,
            requested_to_realized,
            cause,
        } => PrefixErrorFacts {
            prefix: RelationPrefixFacts {
                requested,
                realized,
                requested_to_realized,
            },
            cause,
        },
    }
}

pub(in super::super) fn from_completion_error<Req: Eq + Clone, Real: Eq + Clone, Dec, Val>(
    error: CandidateRelationsCompletionError<Req, Real, Dec, Val>,
) -> CompletionErrorFacts<Req, Real, Dec, Val> {
    match error {
        CandidateRelationsCompletionError::ChangedRelation {
            prefix,
            changed,
            changed_to_realized,
            cause,
        } => CompletionErrorFacts {
            prefix: prefix_facts(prefix),
            changed,
            changed_to_realized,
            cause,
        },
    }
}

pub(in super::super) fn materialized<P: Problem>(
    problem: &P,
    facts: &CandidateFacts<P>,
    state: P::State,
    state_ordinal: crate::event::StateOrdinal,
) -> ProposalProgressFacts<P> {
    ProposalProgressFacts::Materialized {
        attempted: facts.attempted().clone(),
        relations: facts.relations().clone(),
        state_ordinal,
        state_key: problem.state_key(&state).clone(),
    }
}

pub(in super::super) fn stopped<P: Problem>(
    progress: ProposalProgressFacts<P>,
    stop: LivePhaseStop<P::Work, ProposalRoot<'_, P>>,
    expected: &ProposalRoot<'_, P>,
) -> ProposalTerminalFacts<P> {
    super::consume_root(stop.prefix, expected);
    ProposalTerminalFacts::Stopped {
        progress,
        receipt: stop.receipt,
        remaining: stop.remaining,
    }
}

pub(in super::super) fn accounting<P: Problem>(
    progress: ProposalProgressFacts<P>,
    rejection: crate::work::LiveAccountingRejectionEvidence<P::Work, ProposalRoot<'_, P>>,
    expected: &ProposalRoot<'_, P>,
) -> ProposalTerminalFacts<P> {
    ProposalTerminalFacts::AccountingRejected {
        progress,
        rejection: super::accounting_rejection(rejection, expected),
    }
}

pub(in super::super) fn selection_composition<P: Problem>(
    progress: ProposalProgressFacts<P>,
    stop: LivePhaseStop<P::Work, ProposalRoot<'_, P>>,
    error: super::SelectionCompositionErrorFacts<P>,
    expected: &ProposalRoot<'_, P>,
) -> ProposalTerminalFacts<P> {
    super::consume_root(stop.prefix, expected);
    ProposalTerminalFacts::SelectionCompositionRejected {
        progress,
        receipt: stop.receipt,
        remaining: stop.remaining,
        error,
    }
}

pub(in super::super) fn operator_selection<P: Problem>(
    progress: ProposalProgressFacts<P>,
    stop: LivePhaseStop<P::Work, ProposalRoot<'_, P>>,
    rejection: crate::portfolio::OperatorSelectionRejectionEvidence<
        <<P::Work as crate::work::WorkSpec>::Selection as crate::work::SelectionSpec>::ArbitrationUsed,
    >,
    expected: &ProposalRoot<'_, P>,
) -> ProposalTerminalFacts<P> {
    super::consume_root(stop.prefix, expected);
    ProposalTerminalFacts::OperatorSelectionRejected {
        progress,
        receipt: stop.receipt,
        remaining: stop.remaining,
        rejection,
    }
}

pub(in super::super) fn operator_selection_accounting<P: Problem>(
    progress: ProposalProgressFacts<P>,
    rejection: crate::portfolio::OperatorSelectionRejectionEvidence<
        <<P::Work as crate::work::WorkSpec>::Selection as crate::work::SelectionSpec>::ArbitrationUsed,
    >,
    accounting: crate::work::LiveAccountingRejectionEvidence<P::Work, ProposalRoot<'_, P>>,
    expected: &ProposalRoot<'_, P>,
) -> ProposalTerminalFacts<P> {
    ProposalTerminalFacts::OperatorSelectionAccountingRejected {
        progress,
        rejection,
        accounting: super::accounting_rejection(accounting, expected),
    }
}

impl<P: Problem> PartialEq for ActionFacts<P> {
    fn eq(&self, other: &Self) -> bool {
        self.action_ordinal == other.action_ordinal && self.action == other.action
    }
}

impl<P: Problem> Eq for ActionFacts<P> {}

impl<P: Problem> PartialEq for ProposalProgressFacts<P> {
    fn eq(&self, other: &Self) -> bool {
        if let Some(equal) = materialized_equal(self, other) {
            return equal;
        }
        match (self, other) {
            (Self::Unselected, Self::Unselected) => true,
            (
                Self::Selected {
                    action: left_action,
                    requested: left_requested,
                },
                Self::Selected {
                    action: right_action,
                    requested: right_requested,
                },
            ) => left_action == right_action && left_requested == right_requested,
            (
                Self::Realized {
                    action: left_action,
                    relations: left_relations,
                },
                Self::Realized {
                    action: right_action,
                    relations: right_relations,
                },
            )
            | (
                Self::RepairConstructed {
                    action: left_action,
                    relations: left_relations,
                },
                Self::RepairConstructed {
                    action: right_action,
                    relations: right_relations,
                },
            ) => left_action == right_action && left_relations == right_relations,
            (
                Self::Attempted {
                    action: left_action,
                    relations: left_relations,
                    ordinal: left_ordinal,
                    evidence: left_evidence,
                },
                Self::Attempted {
                    action: right_action,
                    relations: right_relations,
                    ordinal: right_ordinal,
                    evidence: right_evidence,
                },
            ) => {
                left_action == right_action
                    && left_relations == right_relations
                    && left_ordinal == right_ordinal
                    && left_evidence == right_evidence
            }
            (Self::InvalidAction { action: left }, Self::InvalidAction { action: right }) => {
                left == right
            }
            (
                Self::InvalidRequestedRelation {
                    action: left_action,
                    error: left_error,
                },
                Self::InvalidRequestedRelation {
                    action: right_action,
                    error: right_error,
                },
            ) => left_action == right_action && left_error == right_error,
            (
                Self::InvalidChangedRelation {
                    action: left_action,
                    ordinal: left_ordinal,
                    evidence: left_evidence,
                    state_key: left_state_key,
                    error: left_error,
                },
                Self::InvalidChangedRelation {
                    action: right_action,
                    ordinal: right_ordinal,
                    evidence: right_evidence,
                    state_key: right_state_key,
                    error: right_error,
                },
            ) => {
                left_action == right_action
                    && left_ordinal == right_ordinal
                    && left_evidence == right_evidence
                    && left_state_key == right_state_key
                    && left_error == right_error
            }
            _ => false,
        }
    }
}

fn materialized_equal<P: Problem>(
    left: &ProposalProgressFacts<P>,
    right: &ProposalProgressFacts<P>,
) -> Option<bool> {
    let (
        ProposalProgressFacts::Materialized {
            attempted: left_attempted,
            relations: left_relations,
            state_ordinal: left_state_ordinal,
            state_key: left_state_key,
        },
        ProposalProgressFacts::Materialized {
            attempted: right_attempted,
            relations: right_relations,
            state_ordinal: right_state_ordinal,
            state_key: right_state_key,
        },
    ) = (left, right)
    else {
        return None;
    };
    Some(
        left_attempted == right_attempted
            && left_relations == right_relations
            && left_state_ordinal == right_state_ordinal
            && left_state_key == right_state_key,
    )
}

impl<P: Problem> Eq for ProposalProgressFacts<P> {}

impl<P: Problem> ProposalProgressFacts<P> {
    pub(crate) fn materialized(
        problem: &P,
        facts: &CandidateFacts<P>,
        state: P::State,
        state_ordinal: crate::event::StateOrdinal,
    ) -> Self {
        materialized(problem, facts, state, state_ordinal)
    }
}

impl<P: Problem> ProposalTerminalFacts<P> {
    pub(crate) fn remaining(&self) -> &PhaseWorkRemaining<P::Work> {
        match self {
            Self::Stopped { remaining, .. }
            | Self::SelectionCompositionRejected { remaining, .. }
            | Self::OperatorSelectionRejected { remaining, .. } => remaining,
            Self::AccountingRejected { rejection, .. } => rejection.remaining(),
            Self::OperatorSelectionAccountingRejected { accounting, .. } => accounting.remaining(),
        }
    }
}

impl<P: Problem> Clone for ProposalTerminalFacts<P> {
    fn clone(&self) -> Self {
        match self {
            Self::Stopped {
                progress,
                receipt,
                remaining,
            } => Self::Stopped {
                progress: progress.clone(),
                receipt: receipt.clone(),
                remaining: remaining.clone(),
            },
            Self::AccountingRejected {
                progress,
                rejection,
            } => Self::AccountingRejected {
                progress: progress.clone(),
                rejection: rejection.clone(),
            },
            Self::SelectionCompositionRejected {
                progress,
                receipt,
                remaining,
                error,
            } => Self::SelectionCompositionRejected {
                progress: progress.clone(),
                receipt: receipt.clone(),
                remaining: remaining.clone(),
                error: error.clone(),
            },
            Self::OperatorSelectionRejected {
                progress,
                receipt,
                remaining,
                rejection,
            } => Self::OperatorSelectionRejected {
                progress: progress.clone(),
                receipt: receipt.clone(),
                remaining: remaining.clone(),
                rejection: rejection.clone(),
            },
            Self::OperatorSelectionAccountingRejected {
                progress,
                rejection,
                accounting,
            } => Self::OperatorSelectionAccountingRejected {
                progress: progress.clone(),
                rejection: rejection.clone(),
                accounting: accounting.clone(),
            },
        }
    }
}

impl<P: Problem> PartialEq for ProposalTerminalFacts<P> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Stopped {
                    progress: left_progress,
                    receipt: left_receipt,
                    remaining: left_remaining,
                },
                Self::Stopped {
                    progress: right_progress,
                    receipt: right_receipt,
                    remaining: right_remaining,
                },
            ) => {
                left_progress == right_progress
                    && left_receipt == right_receipt
                    && left_remaining == right_remaining
            }
            (
                Self::AccountingRejected {
                    progress: left_progress,
                    rejection: left_rejection,
                },
                Self::AccountingRejected {
                    progress: right_progress,
                    rejection: right_rejection,
                },
            ) => left_progress == right_progress && left_rejection == right_rejection,
            (
                Self::SelectionCompositionRejected {
                    progress: left_progress,
                    receipt: left_receipt,
                    remaining: left_remaining,
                    error: left_error,
                },
                Self::SelectionCompositionRejected {
                    progress: right_progress,
                    receipt: right_receipt,
                    remaining: right_remaining,
                    error: right_error,
                },
            ) => {
                left_progress == right_progress
                    && left_receipt == right_receipt
                    && left_remaining == right_remaining
                    && left_error == right_error
            }
            (
                Self::OperatorSelectionRejected {
                    progress: left_progress,
                    receipt: left_receipt,
                    remaining: left_remaining,
                    rejection: left_rejection,
                },
                Self::OperatorSelectionRejected {
                    progress: right_progress,
                    receipt: right_receipt,
                    remaining: right_remaining,
                    rejection: right_rejection,
                },
            ) => {
                left_progress == right_progress
                    && left_receipt == right_receipt
                    && left_remaining == right_remaining
                    && left_rejection == right_rejection
            }
            (
                Self::OperatorSelectionAccountingRejected {
                    progress: left_progress,
                    rejection: left_rejection,
                    accounting: left_accounting,
                },
                Self::OperatorSelectionAccountingRejected {
                    progress: right_progress,
                    rejection: right_rejection,
                    accounting: right_accounting,
                },
            ) => {
                left_progress == right_progress
                    && left_rejection == right_rejection
                    && left_accounting == right_accounting
            }
            _ => false,
        }
    }
}

impl<P: Problem> Eq for ProposalTerminalFacts<P> {}
