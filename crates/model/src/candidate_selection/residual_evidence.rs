// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use crate::{BackendEvidence, BackendSlot, CandidateSelectionTerminalCause};

/// Failure extracting the unique terminal cause from residual evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum CandidateSelectionTerminalCauseEvidenceError {
    /// No terminal cause was present.
    #[error("candidate-selection residual evidence is missing a terminal cause")]
    Missing,
    /// More than one terminal cause was present.
    #[error("candidate-selection residual evidence repeats its terminal cause")]
    Duplicate,
    /// The cause belongs to another backend identity.
    #[error(
        "candidate-selection terminal cause belongs to backend {observed:?}, expected {expected:?}"
    )]
    BackendMismatch {
        /// Expected backend identity.
        expected: BackendSlot,
        /// Observed backend identity.
        observed: BackendSlot,
    },
}

/// Backend-specific evidence retained after the common terminal envelope.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum CandidateSelectionResidualEvidence {
    /// The backend observed no additional event for this terminal.
    None,
    /// At least one backend-specific event was observed.
    Present {
        /// First event, making the non-empty invariant structural.
        first: Box<BackendEvidence>,
        /// Remaining events in deterministic backend order.
        rest: Vec<BackendEvidence>,
    },
}

impl CandidateSelectionResidualEvidence {
    /// Constructs an explicit no-additional-evidence state.
    #[must_use]
    pub const fn none() -> Self {
        Self::None
    }

    /// Constructs a one-event state.
    #[must_use]
    pub fn one(first: BackendEvidence) -> Self {
        Self::Present {
            first: Box::new(first),
            rest: Vec::new(),
        }
    }

    /// Converts a dynamic event sequence into the closed absence/non-empty sum.
    #[must_use]
    pub fn from_events(mut events: Vec<BackendEvidence>) -> Self {
        if events.is_empty() {
            return Self::None;
        }
        let first = Box::new(events.remove(0));
        Self::Present {
            first,
            rest: events,
        }
    }

    /// Appends one backend event while retaining the structural non-empty invariant.
    #[must_use]
    pub fn with_event(self, event: BackendEvidence) -> Self {
        match self {
            Self::None => Self::one(event),
            Self::Present { first, mut rest } => {
                rest.push(event);
                Self::Present { first, rest }
            }
        }
    }

    /// Separates the unique typed terminal cause from all other evidence.
    pub fn split_terminal_cause(
        self,
        expected: BackendSlot,
    ) -> Result<(CandidateSelectionTerminalCause, Self), CandidateSelectionTerminalCauseEvidenceError>
    {
        let mut cause = None;
        let mut remaining = Vec::new();
        for event in self.into_events() {
            match event.into_candidate_selection_terminal_cause() {
                Ok((backend, observed)) => {
                    if backend != expected {
                        return Err(
                            CandidateSelectionTerminalCauseEvidenceError::BackendMismatch {
                                expected,
                                observed: backend,
                            },
                        );
                    }
                    if cause.replace(observed).is_some() {
                        return Err(CandidateSelectionTerminalCauseEvidenceError::Duplicate);
                    }
                }
                Err(other) => remaining.push(*other),
            }
        }
        cause
            .map(|terminal_cause| (terminal_cause, Self::from_events(remaining)))
            .ok_or(CandidateSelectionTerminalCauseEvidenceError::Missing)
    }

    pub(crate) fn into_events(self) -> Vec<BackendEvidence> {
        match self {
            Self::None => Vec::new(),
            Self::Present { first, mut rest } => {
                rest.insert(0, *first);
                rest
            }
        }
    }
}
