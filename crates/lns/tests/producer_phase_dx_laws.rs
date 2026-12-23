// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws for the evidence-preserving `ProducerPhase` convenience API.

use constraint_solver_lns::{
    CandidateValidationErrorData, PhaseFailure, PhaseFailureCode, ProducerPhase,
};

#[test]
fn candidate_validation_wrapper_exposes_its_typed_source() {
    let error = CandidateValidationErrorData::Realization(PhaseFailure::new(
        PhaseFailureCode::OutputRejected,
        17,
    ));

    let source =
        std::error::Error::source(&error).and_then(|source| source.downcast_ref::<PhaseFailure>());
    assert_eq!(
        source.copied(),
        Some(PhaseFailure::new(PhaseFailureCode::OutputRejected, 17)),
        "generic error-chain tooling sees the exact typed problem cause",
    );
}

#[test]
fn map_output_changes_only_completed_output() {
    let completed = ProducerPhase::<_, _, &str, &str>::completed(7_u8, 3_u16)
        .map_output(|output| usize::from(output) + 1);

    match completed {
        ProducerPhase::Completed { output, used } => {
            assert_eq!(output, 8);
            assert_eq!(used, 3);
        }
        ProducerPhase::Failed { .. } | ProducerPhase::Unavailable { .. } => {
            panic!("completed output became a stop")
        }
    }
}

#[test]
fn map_output_retains_executed_failure_without_calling_mapper() {
    let failed = ProducerPhase::<u8, _, _, &str>::failed(5_u16, "backend rejected")
        .map_output(|_| panic!("a failed phase has no output to map"));

    match failed {
        ProducerPhase::Failed { used, failure } => {
            assert_eq!(used, 5);
            assert_eq!(failure, "backend rejected");
        }
        ProducerPhase::Completed { .. } | ProducerPhase::Unavailable { .. } => {
            panic!("executed failure changed variant")
        }
    }
}

#[test]
fn map_output_retains_precondition_without_calling_mapper() {
    let unavailable = ProducerPhase::<u8, u16, &str, _>::unavailable("empty scope")
        .map_output(|_| panic!("an unavailable phase has no output to map"));

    match unavailable {
        ProducerPhase::Unavailable { cause } => assert_eq!(cause, "empty scope"),
        ProducerPhase::Completed { .. } | ProducerPhase::Failed { .. } => {
            panic!("precondition changed variant")
        }
    }
}
