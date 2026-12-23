// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_model::{
    BackendEvidence, CandidateSelectionBackendFailurePhase, CandidateSelectionPreparationCause,
    CandidateSelectionRestorationCause, CandidateSelectionRestorationObservation,
    CandidateSelectionSearchCause, CandidateSelectionSearchInvariant,
};

use crate::capability::BACKEND_SLOT;
use crate::engine::{SearchFailure, SearchInvariant};
use crate::state::RestorationFailure;

pub(crate) fn evidence(
    phase: CandidateSelectionBackendFailurePhase,
    failure: SearchFailure,
) -> BackendEvidence {
    let cause = match failure {
        SearchFailure::CounterOverflow(error) => CandidateSelectionSearchCause::CounterOverflow {
            counter: error.counter,
            current: error.current,
            increment: error.increment,
        },
        SearchFailure::ScoreValidation(cause) => {
            CandidateSelectionSearchCause::ScoreValidation(cause)
        }
        SearchFailure::OutcomeProjection(cause) => {
            CandidateSelectionSearchCause::OutcomeProjection(cause)
        }
        SearchFailure::PoolRetention(cause) => CandidateSelectionSearchCause::PoolRetention(cause),
        SearchFailure::RestorationFailure(restoration) => {
            CandidateSelectionSearchCause::Restoration(restoration_cause(restoration))
        }
        SearchFailure::InvariantViolation(invariant) => invariant_cause(invariant),
    };
    BackendEvidence::CandidateSelectionBackendFailureCause {
        backend: BACKEND_SLOT,
        phase,
        cause,
    }
}

fn restoration_cause(restoration: RestorationFailure) -> CandidateSelectionRestorationCause {
    match restoration {
        RestorationFailure::DomainMarkBeyondTrail { mark, trail } => {
            CandidateSelectionRestorationCause::DomainMarkBeyondTrail { mark, trail }
        }
        RestorationFailure::QueueMarkBeyondTrail { mark, trail } => {
            CandidateSelectionRestorationCause::QueueMarkBeyondTrail { mark, trail }
        }
        RestorationFailure::LogicalMarkBeyondTrail { mark, trail } => {
            CandidateSelectionRestorationCause::LogicalMarkBeyondTrail { mark, trail }
        }
        RestorationFailure::EnqueueMismatch { expected, observed } => {
            CandidateSelectionRestorationCause::EnqueueMismatch {
                expected,
                observed: observed.map_or(
                    CandidateSelectionRestorationObservation::Missing,
                    CandidateSelectionRestorationObservation::Item,
                ),
            }
        }
        RestorationFailure::QueueNotEmpty { len } => {
            CandidateSelectionRestorationCause::QueueNotEmpty { len }
        }
        RestorationFailure::PendingDomain { item } => {
            CandidateSelectionRestorationCause::PendingDomain { item }
        }
        RestorationFailure::DomainItemMissing { item, domain_count } => {
            CandidateSelectionRestorationCause::DomainItemMissing { item, domain_count }
        }
    }
}

fn invariant_cause(invariant: SearchInvariant) -> CandidateSelectionSearchCause {
    match invariant {
        SearchInvariant::Preparation(cause) => {
            CandidateSelectionSearchCause::Preparation(match cause {
                crate::preparation::PrepareInvariant::MissingItem { item } => {
                    CandidateSelectionPreparationCause::MissingItem { item }
                }
                crate::preparation::PrepareInvariant::CandidateOrdinal { item, ordinal } => {
                    CandidateSelectionPreparationCause::CandidateOrdinal { item, ordinal }
                }
                crate::preparation::PrepareInvariant::SharedItemKey { left, right } => {
                    CandidateSelectionPreparationCause::SharedItemKey { left, right }
                }
                crate::preparation::PrepareInvariant::MissingSingleton { item } => {
                    CandidateSelectionPreparationCause::MissingSingleton { item }
                }
            })
        }
        SearchInvariant::MissingSingleton { item } => {
            CandidateSelectionSearchCause::InvariantViolation {
                invariant: CandidateSelectionSearchInvariant::MissingSingleton { item },
            }
        }
        SearchInvariant::MissingCandidate { item, ordinal } => {
            CandidateSelectionSearchCause::InvariantViolation {
                invariant: CandidateSelectionSearchInvariant::MissingCandidate { item, ordinal },
            }
        }
        SearchInvariant::MissingNeighborMask { item, ordinal } => {
            CandidateSelectionSearchCause::InvariantViolation {
                invariant: CandidateSelectionSearchInvariant::MissingNeighborMask { item, ordinal },
            }
        }
        SearchInvariant::EmptyDomain { item } => {
            CandidateSelectionSearchCause::InvariantViolation {
                invariant: CandidateSelectionSearchInvariant::EmptyDomain { item },
            }
        }
        SearchInvariant::MissingArc { arc } => CandidateSelectionSearchCause::InvariantViolation {
            invariant: CandidateSelectionSearchInvariant::MissingArc { arc },
        },
    }
}
