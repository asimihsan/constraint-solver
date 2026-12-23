// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::ffi::OsString;
use std::num::NonZeroUsize;

use super::*;
use constraint_solver_core::{
    BackendEvidence, CandidateSelectionPoolStatus, CandidateSelectionStatus, ConstraintDecl,
    EntityId, check_candidate_selection_assignment,
};

#[test]
fn catalog_names_are_stable() {
    assert_eq!(
        CandidateProfileCase::ALL.map(CandidateProfileCase::name),
        [
            "sparse-sat",
            "dense-sat",
            "singleton-cascade-sat",
            "singleton-conflict-unsat",
            "graph-coloring-sat",
            "graph-coloring-unsat",
            "late-unsat",
            "disconnected-pool-sat",
        ]
    );
}

#[test]
fn every_case_runs_on_all_candidate_backends() {
    for case in CandidateProfileCase::ALL {
        for backend in [
            CandidateProfileBackend::Small,
            CandidateProfileBackend::Pumpkin,
            CandidateProfileBackend::ConflictGraph,
        ] {
            let result = run(case, backend, NonZeroU64::MIN);
            assert!(result.is_ok(), "profile case failed: {result:?}");
            let Ok(summary) = result else { continue };
            assert_eq!(summary.repetitions, NonZeroU64::MIN);
            assert_eq!(
                summary.feasible == summary.repetitions.get(),
                case.expected_satisfiable()
            );
        }
    }
}

#[test]
fn prepared_workload_repeats_one_solve_boundary() {
    let workload = CandidateProfileWorkload::prepare(
        CandidateProfileCase::SparseSat,
        CandidateProfileBackend::ConflictGraph,
    )
    .expect("profile workload must prepare");
    let repetitions = NonZeroU64::new(3).expect("three is nonzero");
    let summary = workload
        .run(repetitions)
        .expect("prepared workload must solve repeatedly");
    assert_eq!(summary.repetitions, repetitions);
    assert_eq!(summary.feasible, repetitions.get());
    assert_eq!(summary.infeasible, 0);
}

#[test]
fn singleton_cascade_has_one_unique_assignment() {
    let model = match singleton_cascade_model() {
        Ok(model) => model,
        Err(error) => panic!("cascade model must build: {error}"),
    };
    let lowering = match model.lower_to_candidate_selection_problem() {
        Ok(lowering) => lowering,
        Err(error) => panic!("cascade model must lower: {error:?}"),
    };
    let report = solve_candidate_problem(
        &SmallCandidateSelectionBackend,
        &lowering.problem,
        constraint_solver_core::CpSolveBudget::unbounded(),
    );
    assert_eq!(report.status(), CpSolveStatus::Optimal);
    let assignment = report.assignment().cloned().unwrap_or_default();
    assert_eq!(assignment.choices.len(), 10);
    assert_eq!(
        assignment.get("item-00").map(ToString::to_string),
        Some("candidate-00".to_owned())
    );
    for item in 1_usize..10_usize {
        let item_id = format!("item-{item:02}");
        assert_eq!(
            assignment.get(item_id.as_str()).map(ToString::to_string),
            Some("candidate-01".to_owned())
        );
    }
}

#[test]
fn mixed_repetition_status_is_rejected() {
    let error = validate_repetition_counts(CandidateProfileCase::SparseSat, 3, 2, 1);
    assert!(matches!(
        error,
        Err(ProfileError::RepetitionMismatch { .. })
    ));
}

#[test]
fn parser_requires_explicit_repetition_count() {
    let error = run_args([OsString::from("--case"), OsString::from("sparse-sat")]);
    assert!(matches!(
        error,
        Err(ProfileError::MissingArgument("--backend"))
    ));
}

#[test]
fn selectors_reject_unknown_case_and_backend() {
    assert!(matches!(
        CandidateProfileCase::parse("missing-case"),
        Err(ProfileError::UnknownCase(_))
    ));
    assert!(matches!(
        CandidateProfileBackend::parse("missing-backend"),
        Err(ProfileError::UnknownBackend(_))
    ));
}

#[test]
fn pool_requests_cover_k_one_and_k_eight_without_vacuous_rows() {
    let backends = [
        CandidateProfileBackend::Small,
        CandidateProfileBackend::Pumpkin,
        CandidateProfileBackend::ConflictGraph,
    ];
    let disconnected_k1 = pool_reports(
        CandidateProfileCase::DisconnectedPoolSat,
        backends,
        NonZeroUsize::MIN,
    );
    assert_pool_parity(
        &disconnected_k1,
        CandidateSelectionStatus::Optimal,
        CandidateSelectionPoolStatus::SingleCandidate,
        1,
    );
    let disconnected_k8 = pool_reports(
        CandidateProfileCase::DisconnectedPoolSat,
        backends,
        NonZeroUsize::new(8).expect("eight"),
    );
    assert_pool_parity(
        &disconnected_k8,
        CandidateSelectionStatus::Optimal,
        CandidateSelectionPoolStatus::Truncated,
        8,
    );
    let singleton_k8 = pool_reports(
        CandidateProfileCase::SingletonCascadeSat,
        backends,
        NonZeroUsize::new(8).expect("eight"),
    );
    assert_pool_parity(
        &singleton_k8,
        CandidateSelectionStatus::Optimal,
        CandidateSelectionPoolStatus::Exhausted,
        1,
    );
}

fn pool_reports(
    case: CandidateProfileCase,
    backends: [CandidateProfileBackend; 3],
    requested: NonZeroUsize,
) -> Vec<constraint_solver_core::CandidateSelectionPoolReport> {
    backends
        .iter()
        .map(|backend| {
            CandidateProfileWorkload::prepare(case, *backend)
                .expect("pool fixture must prepare")
                .run_pool(requested)
                .expect("pool fixture must solve")
        })
        .collect()
}

fn assert_pool_parity(
    reports: &[constraint_solver_core::CandidateSelectionPoolReport],
    status: CandidateSelectionStatus,
    pool_status: CandidateSelectionPoolStatus,
    returned_count: usize,
) {
    let expected_assignments = reports[0]
        .solutions()
        .iter()
        .map(|solution| solution.assignment.clone())
        .collect::<Vec<_>>();
    for report in reports {
        assert_eq!(report.status(), status);
        assert_eq!(report.pool_status(), pool_status);
        assert_eq!(report.returned_count(), returned_count);
        assert_eq!(
            report
                .solutions()
                .iter()
                .map(|solution| solution.assignment.clone())
                .collect::<Vec<_>>(),
            expected_assignments
        );
    }
}

#[test]
fn graph_coloring_backends_have_checked_canonical_prefixes() {
    let mut prefixes = Vec::new();
    for backend in [
        CandidateProfileBackend::Small,
        CandidateProfileBackend::Pumpkin,
        CandidateProfileBackend::ConflictGraph,
    ] {
        let workload =
            CandidateProfileWorkload::prepare(CandidateProfileCase::GraphColoringSat, backend)
                .expect("graph-coloring fixture must prepare");
        let report = workload
            .run_pool(NonZeroUsize::new(8).expect("eight"))
            .expect("graph-coloring pool must solve");
        assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
        assert_eq!(report.returned_count(), report.solutions().len());
        prefixes.push(
            report
                .solutions()
                .iter()
                .map(|solution| solution.assignment.clone())
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(prefixes[0], prefixes[1], "Small/Pumpkin canonical parity");
    assert_eq!(
        prefixes[1], prefixes[2],
        "Pumpkin/conflict-graph canonical parity"
    );
    let mut reversed = prefixes[2].clone();
    reversed.reverse();
    assert_ne!(
        prefixes[0], reversed,
        "reversed pool must fail canonical parity"
    );
}

#[test]
fn checker_negative_control_rejects_corrupted_assignment() {
    let model = graph_coloring_model("checker-negative", 4, 3, false)
        .expect("graph-coloring fixture must build");
    let lowering = model
        .lower_to_candidate_selection_problem()
        .expect("graph-coloring fixture must lower");
    let report = solve_candidate_problem(
        &SmallCandidateSelectionBackend,
        &lowering.problem,
        constraint_solver_core::CpSolveBudget::unbounded(),
    );
    let mut assignment = report
        .assignment()
        .cloned()
        .expect("SAT fixture has assignment");
    assignment.insert(EntityId::from("vertex-00"), EntityId::from("not-a-color"));
    let check = check_candidate_selection_assignment(&lowering.problem, &assignment, "corrupt");
    assert!(!check.valid, "independent checker must reject corruption");
}

#[test]
fn graph_coloring_unsat_is_not_vacuous() {
    let sat = CandidateProfileWorkload::prepare(
        CandidateProfileCase::GraphColoringSat,
        CandidateProfileBackend::Small,
    )
    .expect("SAT coloring fixture");
    let unsat = CandidateProfileWorkload::prepare(
        CandidateProfileCase::GraphColoringUnsat,
        CandidateProfileBackend::Small,
    )
    .expect("UNSAT coloring fixture");
    assert_eq!(sat.run(NonZeroU64::MIN).expect("SAT run").feasible, 1);
    assert_eq!(unsat.run(NonZeroU64::MIN).expect("UNSAT run").infeasible, 1);

    let mut relaxed_model =
        graph_coloring_model("relaxed-coloring", 4, 3, true).expect("UNSAT coloring fixture");
    relaxed_model.constraints.retain(|constraint| {
        !matches!(
            constraint,
            ConstraintDecl::ForbiddenPair { left, right }
                if ((left.item.as_str() == "vertex-00" && right.item.as_str() == "vertex-01")
                    || (left.item.as_str() == "vertex-01" && right.item.as_str() == "vertex-00"))
        )
    });
    let lowering = relaxed_model
        .lower_to_candidate_selection_problem()
        .expect("relaxed coloring must lower");
    let report = solve_candidate_problem(
        &SmallCandidateSelectionBackend,
        &lowering.problem,
        constraint_solver_core::CpSolveBudget::unbounded(),
    );
    assert_eq!(
        report.status(),
        CandidateSelectionStatus::Optimal,
        "removing one clique edge must change the bounded fixture result"
    );
}

#[test]
fn late_unsat_reports_positive_conflict_graph_backtracks() {
    let workload = CandidateProfileWorkload::prepare(
        CandidateProfileCase::LateUnsat,
        CandidateProfileBackend::ConflictGraph,
    )
    .expect("late-UNSAT fixture must prepare");
    let report = workload
        .run_pool(NonZeroUsize::MIN)
        .expect("late-UNSAT pool must solve");
    let backtracks = report
        .evidence()
        .iter()
        .find_map(|evidence| {
            if let BackendEvidence::CandidateSelectionSearchWork { work, .. } = evidence {
                Some(work.backtracks)
            } else {
                None
            }
        })
        .unwrap_or(0);
    assert!(backtracks > 0, "late-UNSAT must exercise backtracking");
}
