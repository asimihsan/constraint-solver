// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use crate::search::Problem;

use super::{ActionFacts, ProposalProgressFacts};

impl<P: Problem> Clone for ActionFacts<P> {
    fn clone(&self) -> Self {
        Self {
            action_ordinal: self.action_ordinal,
            action: self.action.clone(),
        }
    }
}

impl<P: Problem> Clone for ProposalProgressFacts<P> {
    fn clone(&self) -> Self {
        match self {
            Self::Unselected => Self::Unselected,
            Self::Selected { action, requested } => Self::Selected {
                action: action.clone(),
                requested: requested.clone(),
            },
            Self::Realized { action, relations } => Self::Realized {
                action: action.clone(),
                relations: relations.clone(),
            },
            Self::RepairConstructed { action, relations } => Self::RepairConstructed {
                action: action.clone(),
                relations: relations.clone(),
            },
            Self::Attempted {
                action,
                relations,
                ordinal,
                evidence,
            } => Self::Attempted {
                action: action.clone(),
                relations: relations.clone(),
                ordinal: *ordinal,
                evidence: evidence.clone(),
            },
            Self::Materialized {
                attempted,
                relations,
                state_ordinal,
                state_key,
            } => Self::Materialized {
                attempted: attempted.clone(),
                relations: relations.clone(),
                state_ordinal: *state_ordinal,
                state_key: state_key.clone(),
            },
            Self::InvalidAction { action } => Self::InvalidAction {
                action: action.clone(),
            },
            Self::InvalidRequestedRelation { action, error } => Self::InvalidRequestedRelation {
                action: action.clone(),
                error: error.clone(),
            },
            Self::InvalidChangedRelation {
                action,
                ordinal,
                evidence,
                state_key,
                error,
            } => Self::InvalidChangedRelation {
                action: action.clone(),
                ordinal: *ordinal,
                evidence: evidence.clone(),
                state_key: state_key.clone(),
                error: error.clone(),
            },
        }
    }
}
