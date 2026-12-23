// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated laws for the ordinary/DHAT registered-workload boundary.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding normalizes generated values before constructing descriptors"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_cli::candidate_profile::{CandidateProfileBackend, CandidateProfileCase};
use constraint_solver_cli::profile_workload::{
    CandidateWorkloadDescriptor, LnsSelector, LnsWorkload, LnsWorkloadDescriptor,
    RegisteredWorkload, WorkloadTerminal, parse_args, prepare_registered_workload,
};
use proptest::prelude::{ProptestConfig, any, proptest};

fn descriptor(
    workload_tag: u8,
    seed: u64,
    count_tag: u8,
    destroy_tag: u8,
    iterations_tag: u8,
) -> RegisteredWorkload {
    if workload_tag.rem_euclid(4) == 0 {
        const CASES: [CandidateProfileCase; 8] = [
            CandidateProfileCase::SparseSat,
            CandidateProfileCase::DenseSat,
            CandidateProfileCase::SingletonCascadeSat,
            CandidateProfileCase::SingletonConflictUnsat,
            CandidateProfileCase::GraphColoringSat,
            CandidateProfileCase::GraphColoringUnsat,
            CandidateProfileCase::LateUnsat,
            CandidateProfileCase::DisconnectedPoolSat,
        ];
        const BACKENDS: [CandidateProfileBackend; 3] = [
            CandidateProfileBackend::Small,
            CandidateProfileBackend::Pumpkin,
            CandidateProfileBackend::ConflictGraph,
        ];
        return RegisteredWorkload::Candidate(CandidateWorkloadDescriptor {
            case: CASES[usize::from(destroy_tag).rem_euclid(CASES.len())],
            backend: BACKENDS[usize::from(iterations_tag).rem_euclid(BACKENDS.len())],
            repetitions: NonZeroU64::new(u64::from(count_tag.rem_euclid(2)).saturating_add(1))
                .expect("normalized repetitions are nonzero"),
        });
    }
    RegisteredWorkload::Lns(LnsWorkloadDescriptor {
        problem: match workload_tag.rem_euclid(4) {
            1 => LnsWorkload::NQueensPermutation,
            2 => LnsWorkload::GraphColouring,
            _ => LnsWorkload::EmployeeScheduling,
        },
        seed_start: seed,
        seed_count: NonZeroU64::new(u64::from(count_tag.rem_euclid(2)).saturating_add(1))
            .expect("normalized count is nonzero"),
        destroy: NonZeroUsize::new(usize::from(destroy_tag.rem_euclid(8)).saturating_add(1))
            .expect("normalized destroy is nonzero"),
        iterations: NonZeroU64::new(u64::from(iterations_tag.rem_euclid(8)).saturating_add(1))
            .expect("normalized iterations are nonzero"),
        selector: None,
    })
}

/// Typed arguments round-trip without losing or inventing any
/// workload field.
fn law_descriptor_arguments_round_trip(workload: &RegisteredWorkload) {
    let parsed = parse_args(
        workload
            .arguments()
            .into_iter()
            .map(std::ffi::OsString::from),
    )
    .expect("typed arguments parse");
    assert_eq!(&parsed, workload, "typed arguments must round-trip");
}

/// The ordinary and allocator-enabled final binaries both prepare and execute
/// this operation; equal descriptors therefore yield byte-identical terminal
/// and readable terminal results.
fn law_prepared_execution_replays(workload: &RegisteredWorkload) {
    let first = prepare_registered_workload(workload.clone())
        .expect("generated workload prepares")
        .run()
        .expect("generated workload runs");
    let second = prepare_registered_workload(workload.clone())
        .expect("generated workload re-prepares")
        .run()
        .expect("generated workload replays");
    assert_eq!(first, second, "prepared execution must replay exactly");
    assert_eq!(
        &first.workload, workload,
        "result must carry the complete workload"
    );
    law_result_terminal_is_framed(&first);
}

/// Terminal evidence is a tagged, inspectable frame.
fn law_result_terminal_is_framed(result: &constraint_solver_cli::profile_workload::WorkloadResult) {
    assert!(
        !result.terminals.is_empty(),
        "result must retain at least one terminal frame"
    );
    let json = serde_json::to_value(result).expect("result is serializable");
    let terminals = json
        .get("terminals")
        .and_then(serde_json::Value::as_array)
        .expect("result has terminal frames");
    assert!(
        terminals
            .iter()
            .all(|terminal| terminal.get("kind").is_some()),
        "every terminal frame must carry its tagged kind"
    );
}

/// Dropping any flag/value pair is rejected rather than silently selecting a
/// different profiling workload.
fn law_missing_meaningful_argument_fails(workload: &RegisteredWorkload, pair_tag: u8) {
    let mut arguments = workload.arguments();
    let pair_count = arguments[1..].as_chunks::<2>().0.len();
    let pair = usize::from(pair_tag).rem_euclid(pair_count);
    let start = pair.saturating_mul(2).saturating_add(1);
    arguments.drain(start..start.saturating_add(2));
    assert!(
        parse_args(arguments.into_iter().map(std::ffi::OsString::from)).is_err(),
        "a missing typed field must fail closed"
    );
}

fn graph_descriptor(selector: LnsSelector) -> RegisteredWorkload {
    RegisteredWorkload::Lns(LnsWorkloadDescriptor {
        problem: LnsWorkload::GraphColouring,
        seed_start: 0,
        seed_count: NonZeroU64::new(1).expect("one run is nonzero"),
        destroy: NonZeroUsize::new(1).expect("one destroyed variable is nonzero"),
        iterations: NonZeroU64::new(1).expect("one iteration is nonzero"),
        selector: Some(selector),
    })
}

fn employee_descriptor(selector: LnsSelector) -> RegisteredWorkload {
    RegisteredWorkload::Lns(LnsWorkloadDescriptor {
        problem: LnsWorkload::EmployeeScheduling,
        seed_start: 0,
        seed_count: NonZeroU64::new(1).expect("one run is nonzero"),
        destroy: NonZeroUsize::new(4).expect("four destroyed variables are nonzero"),
        iterations: NonZeroU64::new(1).expect("one iteration is nonzero"),
        selector: Some(selector),
    })
}

/// Every registered selector has one spelling and survives the
/// descriptor argument boundary without becoming a different policy.
fn law_selector_arguments_round_trip(selector: LnsSelector) {
    let workload = graph_descriptor(selector);
    let parsed = parse_args(
        workload
            .arguments()
            .into_iter()
            .map(std::ffi::OsString::from),
    )
    .expect("selector arguments parse");
    assert_eq!(parsed, workload, "selector arguments must round-trip");
}

/// Selector dispatch remains a deterministic typed workload operation for
/// every policy, including policies with non-empty execution workspaces.
fn law_selector_execution_replays(selector: LnsSelector) {
    let workload = graph_descriptor(selector);
    let first = prepare_registered_workload(workload.clone())
        .expect("selector workload prepares")
        .run()
        .expect("selector workload runs");
    let second = prepare_registered_workload(workload)
        .expect("selector workload re-prepares")
        .run()
        .expect("selector workload replays");
    assert_eq!(first, second, "selector workload must replay exactly");
    assert!(
        first.terminals.iter().all(
            |terminal| matches!(terminal, WorkloadTerminal::Lns(result) if result.iterations == 1)
        ),
        "the result must retain the actual charged iteration count"
    );
}

/// The mixed-arity declared fixture retains the actual charged iteration and a
/// complete readable result. Allocation profiling separately proves which
/// `RelatedWalk` sampling branch this deterministic descriptor executes.
#[test]
fn employee_related_walk_records_actual_iteration() {
    let workload = employee_descriptor(LnsSelector::RelatedWalk);
    let result = prepare_registered_workload(workload)
        .expect("employee workload prepares")
        .run()
        .expect("employee workload runs");
    assert_eq!(result.runs, 1);
    assert_eq!(result.terminals.len(), 1);
    assert!(matches!(
        &result.terminals[0],
        WorkloadTerminal::Lns(terminal) if terminal.iterations == 1
    ));
    let WorkloadTerminal::Lns(terminal) = &result.terminals[0] else {
        panic!("employee scheduling must retain an LNS terminal");
    };
    let constraint_solver_cli::profile_workload::LnsWorkloadTerminal {
        best_score,
        best_state,
        current_score,
        current_state,
        rng_draws,
        ..
    } = terminal.as_ref();
    assert!(rng_draws > &0, "the measured run must consume search draws");
    assert!(best_score.violations <= current_score.violations);
    assert!(matches!(
        (best_state, current_state),
        (
            constraint_solver_cli::profile_workload::WorkloadState::Schedule(_),
            constraint_solver_cli::profile_workload::WorkloadState::Schedule(_)
        )
    ));
}

/// Default-selector descriptors remain readable and their results carry the
/// exact submitted descriptor rather than an opaque surrogate.
#[test]
fn default_selector_serialization_and_results_are_readable() {
    let graph = RegisteredWorkload::Lns(LnsWorkloadDescriptor {
        problem: LnsWorkload::GraphColouring,
        seed_start: 0,
        seed_count: NonZeroU64::new(1).expect("one run is nonzero"),
        destroy: NonZeroUsize::new(1).expect("one destroyed variable is nonzero"),
        iterations: NonZeroU64::new(1).expect("one iteration is nonzero"),
        selector: None,
    });
    let graph_result = prepare_registered_workload(graph.clone())
        .expect("historical graph workload prepares")
        .run()
        .expect("historical graph workload runs");
    let graph_json = serde_json::to_string(&graph).expect("historical descriptor serializes");
    assert!(
        !graph_json.contains("selector"),
        "None selector must stay absent from serialized descriptors"
    );
    let decoded: RegisteredWorkload =
        serde_json::from_str(&graph_json).expect("legacy descriptor deserializes");
    assert_eq!(decoded, graph, "serde default must restore None selector");
    assert_eq!(graph_result.workload, graph);
    assert!(matches!(
        &graph_result.terminals[0],
        WorkloadTerminal::Lns(terminal)
            if terminal.iterations == 1
                && matches!(terminal.best_state,
                    constraint_solver_cli::profile_workload::WorkloadState::ByteAssignments(_))
    ));

    let nqueens = RegisteredWorkload::Lns(LnsWorkloadDescriptor {
        problem: LnsWorkload::NQueensPermutation,
        seed_start: 0,
        seed_count: NonZeroU64::new(1).expect("one run is nonzero"),
        destroy: NonZeroUsize::new(1).expect("one destroyed variable is nonzero"),
        iterations: NonZeroU64::new(1).expect("one iteration is nonzero"),
        selector: None,
    });
    let nqueens_result = prepare_registered_workload(nqueens.clone())
        .expect("historical nqueens workload prepares")
        .run()
        .expect("historical nqueens workload runs");
    assert_eq!(nqueens_result.workload, nqueens);
    assert!(matches!(
        &nqueens_result.terminals[0],
        WorkloadTerminal::Lns(terminal)
            if terminal.iterations == 1
                && matches!(terminal.best_state,
                    constraint_solver_cli::profile_workload::WorkloadState::ByteAssignments(_))
    ));
}

#[test]
fn nqueens_rejects_selector_at_both_typed_boundaries() {
    let arguments = [
        "nqueens-permutation",
        "--seed-start",
        "0",
        "--seed-count",
        "1",
        "--destroy",
        "1",
        "--iterations",
        "1",
        "--selector",
        "random-k",
    ];
    let error = parse_args(arguments.into_iter().map(std::ffi::OsString::from))
        .expect_err("nqueens must reject graph selectors");
    assert!(error.to_string().contains("not supported"));

    let descriptor = RegisteredWorkload::Lns(LnsWorkloadDescriptor {
        problem: LnsWorkload::NQueensPermutation,
        seed_start: 0,
        seed_count: NonZeroU64::new(1).expect("one run is nonzero"),
        destroy: NonZeroUsize::new(1).expect("one destroyed variable is nonzero"),
        iterations: NonZeroU64::new(1).expect("one iteration is nonzero"),
        selector: Some(LnsSelector::RandomK),
    });
    assert!(
        prepare_registered_workload(descriptor).is_err(),
        "direct descriptors must not bypass selector validation"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn registered_selector_contracts(tag in any::<u8>()) {
        let selectors = [
            LnsSelector::RandomK,
            LnsSelector::ConflictedK,
            LnsSelector::IncidenceWeighted,
            LnsSelector::ConflictWalk,
            LnsSelector::RelatedWalk,
        ];
        let selector = selectors[usize::from(tag).rem_euclid(selectors.len())];
        law_selector_arguments_round_trip(selector);
        law_selector_execution_replays(selector);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn registered_workload_contracts(
        workload in any::<u8>(), seed in any::<u64>(), count in any::<u8>(),
        destroy in any::<u8>(), iterations in any::<u8>(), pair in any::<u8>(),
    ) {
        let descriptor = descriptor(workload, seed, count, destroy, iterations);
        law_descriptor_arguments_round_trip(&descriptor);
        law_prepared_execution_replays(&descriptor);
        law_missing_meaningful_argument_fails(&descriptor, pair);
    }
}
