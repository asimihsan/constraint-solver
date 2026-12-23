// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::{StateEvidence, ValidationError};
use crate::{IterationOrdinal, StateOrdinal};
use constraint_solver_lns::DeterministicRng;

pub(super) fn validate_rng_endpoints(
    start: &constraint_solver_lns::RngEvidence,
    terminal: &constraint_solver_lns::RngEvidence,
) -> Result<(), ValidationError> {
    if DeterministicRng::from_evidence(start).is_err() {
        return Err(ValidationError::InvalidStartRngEvidence);
    }
    if DeterministicRng::from_evidence(terminal).is_err() {
        return Err(ValidationError::InvalidTerminalRngEvidence);
    }
    if start.algorithm != terminal.algorithm
        || start.seed != terminal.seed
        || start.stream_id != terminal.stream_id
    {
        return Err(ValidationError::RngStreamMismatch);
    }
    if terminal.draws < start.draws {
        return Err(ValidationError::RngDrawRegression {
            start: start.draws,
            terminal: terminal.draws,
        });
    }
    Ok(())
}

pub(super) fn check_iteration(
    expected: &mut IterationOrdinal,
    observed: IterationOrdinal,
) -> Result<(), ValidationError> {
    if observed != *expected {
        return Err(ValidationError::IterationOrdinal {
            expected: *expected,
            observed,
        });
    }
    *expected = IterationOrdinal::new(expected.get() + 1);
    Ok(())
}

pub(super) fn check_candidate_action(
    action: crate::ActionOrdinal,
    candidate_action: crate::ActionOrdinal,
) -> Result<(), ValidationError> {
    if action != candidate_action {
        return Err(ValidationError::CandidateActionMismatch {
            action,
            candidate_action,
        });
    }
    Ok(())
}

pub(super) fn check_candidate_state<S: Clone + Eq>(
    expected: &mut StateOrdinal,
    observed: &StateEvidence<S>,
) -> Result<(), ValidationError> {
    if observed.ordinal != *expected {
        return Err(ValidationError::CandidateStateOrdinal {
            expected: *expected,
            observed: observed.ordinal,
        });
    }
    *expected = StateOrdinal::new(expected.get() + 1);
    Ok(())
}
