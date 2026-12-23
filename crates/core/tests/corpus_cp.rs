// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::panic,
    reason = "Corpus tests use explicit panic branches for unexpected setup failures."
)]

//! Tiny CP corpus fixtures that double as public modeling API pressure tests.

use std::num::NonZeroU64;

use constraint_solver_core::{
    CpModel, CpSolveBudget, CpSolveStatus, EntityId, ModelBuilder, ModelIr,
    SmallFiniteDomainBackend, SolveAssignment, SolveBackendReport, SolveReport, SolveRequest,
    check_cp_assignment,
};

#[path = "support/cp_oracle.rs"]
mod cp_oracle;

use cp_oracle::{CpOracleOptions, check_cp_report_with_oracle, run_cp_oracle};

const LATIN_SYMBOLS_3: [i64; 3] = [0, 1, 2];

#[derive(Debug)]
struct CpCorpusCase {
    id: &'static str,
    model: ModelIr,
    expected_status: CpSolveStatus,
    expected_soft_score: Option<i64>,
    expected_feasible_count: u64,
    assignment_limit: u64,
}

#[test]
fn cp_corpus_matches_golden_status_scores_and_counts() {
    for case in [
        latin_square_3_fixed_first_row(),
        graph_coloring_triangle_three_colors(),
        graph_coloring_triangle_two_colors_unsat(),
        pigeonhole_three_into_two_unsat(),
        pigeonhole_four_into_three_unsat(),
        pigeonhole_two_into_two_control(),
    ] {
        assert_cp_corpus_case(case);
    }
}

#[test]
#[ignore = "larger generated case for opt-in corpus checks"]
fn larger_generated_cp_cases_compile_through_public_modeling_api() {
    let model = latin_square_4_fixed_first_row_staged();
    let Ok(lowering) = model.lower_to_cp_model() else {
        panic!("4x4 staged Latin square should lower to finite-domain CP");
    };
    assert_eq!(lowering.model.variables.len(), 16);
    assert_eq!(lowering.model.constraints.len(), 12);
}

fn assert_cp_corpus_case(case: CpCorpusCase) {
    let Ok(lowering) = case.model.lower_to_cp_model() else {
        panic!("{} should lower to finite-domain CP", case.id);
    };
    let Some(options) = oracle_options(case.assignment_limit) else {
        panic!("{} should have a positive oracle assignment limit", case.id);
    };
    let report = SolveRequest::exact_cp(&case.model, &SmallFiniteDomainBackend)
        .with_budget(CpSolveBudget::assignment_limit(case.assignment_limit))
        .solve();
    let oracle = run_cp_oracle(&lowering.model, options);

    assert_eq!(report.status, case.expected_status, "{}", case.id);
    assert_eq!(*oracle.status(), case.expected_status, "{}", case.id);
    assert!(
        oracle.assignments_visited() <= case.assignment_limit,
        "{} oracle exceeded assignment limit",
        case.id
    );
    let backend_report = match report.backend_report.as_ref() {
        Some(SolveBackendReport::ExactCp(backend_report)) => backend_report,
        Some(SolveBackendReport::CandidateSelection(_)) => {
            panic!("{} solved through the wrong backend target", case.id)
        }
        None => panic!("{} should run the finite-domain backend", case.id),
    };
    let report_check =
        check_cp_report_with_oracle(&lowering.model, backend_report, options, case.id);
    assert!(
        report_check.valid(),
        "{} oracle comparison failures: {:?}",
        case.id,
        report_check.failures()
    );
    assert_eq!(
        *report_check.oracle_status(),
        case.expected_status,
        "{}",
        case.id
    );
    assert_eq!(
        oracle.feasible_count(),
        case.expected_feasible_count,
        "{}",
        case.id
    );

    match (report_check.assignment_check(), case.expected_soft_score) {
        (Some(check), Some(expected_soft_score)) => {
            assert!(
                check.valid,
                "{} checker failures: {:?}",
                case.id, check.failures
            );
            assert_eq!(
                check
                    .score
                    .as_ref()
                    .map(|score| (score.status, score.score.values().to_vec())),
                Some((
                    constraint_solver_core::EvaluationStatus::ModelFeasible,
                    vec![0, expected_soft_score],
                )),
                "{}",
                case.id
            );
            assert_eq!(
                oracle.score().map(|score| score.values().to_vec()),
                Some(vec![0, expected_soft_score]),
                "{}",
                case.id
            );
            assert_public_cp_assignment(&report, &lowering.model, case.id);
        }
        (None, None) => {}
        _ => panic!("{} emitted an unexpected assignment/score shape", case.id),
    }
}

fn latin_square_3_fixed_first_row() -> CpCorpusCase {
    let mut builder = ModelBuilder::new("corpus-latin-square-3-fixed-first-row");
    for row in 0..3 {
        for column in 0..3 {
            builder.add_enumerated_integer(latin_cell(row, column), vec![0, 1, 2]);
        }
    }
    for row in 0..3 {
        builder.add_all_different((0..3).map(|column| latin_cell(row, column)));
    }
    for (column, symbol) in LATIN_SYMBOLS_3.iter().copied().enumerate() {
        builder.add_all_different((0..3).map(|row| latin_cell(row, column)));
        builder.add_equals_constant(latin_cell(0, column), symbol);
    }
    for (row, values) in [[0, 1, 2], [1, 2, 0], [2, 0, 1]].iter().enumerate() {
        for (column, target) in values.iter().copied().enumerate() {
            builder.add_minimize_abs(
                latin_cell(row, column),
                target,
                1,
                format!("latin-target:{row}:{column}"),
                format!("latin cell {row},{column} target"),
            );
        }
    }

    CpCorpusCase {
        id: "latin-square/3-fixed-first-row",
        model: finish(builder),
        expected_status: CpSolveStatus::Optimal,
        expected_soft_score: Some(0),
        expected_feasible_count: 2,
        assignment_limit: 20_000,
    }
}

fn graph_coloring_triangle_three_colors() -> CpCorpusCase {
    let mut builder = ModelBuilder::new("corpus-graph-coloring-triangle-3");
    for node in ["a", "b", "c"] {
        builder.add_enumerated_integer(graph_node(node), vec![0, 1, 2]);
    }
    add_edge(&mut builder, "a", "b");
    add_edge(&mut builder, "b", "c");
    add_edge(&mut builder, "a", "c");
    for (node, target) in [("a", 0), ("b", 1), ("c", 2)] {
        builder.add_minimize_abs(
            graph_node(node),
            target,
            1,
            format!("graph-target:{node}"),
            format!("graph node {node} target color"),
        );
    }

    CpCorpusCase {
        id: "graph-coloring/triangle-3-colors",
        model: finish(builder),
        expected_status: CpSolveStatus::Optimal,
        expected_soft_score: Some(0),
        expected_feasible_count: 6,
        assignment_limit: 32,
    }
}

fn graph_coloring_triangle_two_colors_unsat() -> CpCorpusCase {
    let mut builder = ModelBuilder::new("corpus-graph-coloring-triangle-2-unsat");
    for node in ["a", "b", "c"] {
        builder.add_enumerated_integer(graph_node(node), vec![0, 1]);
    }
    add_edge(&mut builder, "a", "b");
    add_edge(&mut builder, "b", "c");
    add_edge(&mut builder, "a", "c");

    CpCorpusCase {
        id: "graph-coloring/triangle-2-colors-unsat",
        model: finish(builder),
        expected_status: CpSolveStatus::Infeasible,
        expected_soft_score: None,
        expected_feasible_count: 0,
        assignment_limit: 8,
    }
}

fn pigeonhole_three_into_two_unsat() -> CpCorpusCase {
    let mut builder = ModelBuilder::new("corpus-pigeonhole-3-into-2-unsat");
    for pigeon_index in 0..3 {
        builder.add_enumerated_integer(pigeon(pigeon_index), vec![0, 1]);
    }
    builder.add_all_different((0..3).map(pigeon));

    CpCorpusCase {
        id: "pigeonhole/3-into-2-unsat",
        model: finish(builder),
        expected_status: CpSolveStatus::Infeasible,
        expected_soft_score: None,
        expected_feasible_count: 0,
        assignment_limit: 8,
    }
}

fn pigeonhole_four_into_three_unsat() -> CpCorpusCase {
    let mut builder = ModelBuilder::new("corpus-pigeonhole-4-into-3-unsat");
    for pigeon_index in 0..4 {
        builder.add_enumerated_integer(pigeon(pigeon_index), vec![0, 1, 2]);
    }
    builder.add_all_different((0..4).map(pigeon));

    CpCorpusCase {
        id: "pigeonhole/4-into-3-unsat",
        model: finish(builder),
        expected_status: CpSolveStatus::Infeasible,
        expected_soft_score: None,
        expected_feasible_count: 0,
        assignment_limit: 81,
    }
}

fn pigeonhole_two_into_two_control() -> CpCorpusCase {
    let mut builder = ModelBuilder::new("corpus-pigeonhole-2-into-2-control");
    for pigeon_index in 0..2 {
        builder.add_enumerated_integer(pigeon(pigeon_index), vec![0, 1]);
    }
    builder
        .add_all_different((0..2).map(pigeon))
        .add_minimize_abs(pigeon(0), 0, 1, "pigeon-target:0", "first pigeon target")
        .add_minimize_abs(pigeon(1), 1, 1, "pigeon-target:1", "second pigeon target");

    CpCorpusCase {
        id: "pigeonhole/2-into-2-control",
        model: finish(builder),
        expected_status: CpSolveStatus::Optimal,
        expected_soft_score: Some(0),
        expected_feasible_count: 2,
        assignment_limit: 4,
    }
}

fn latin_square_4_fixed_first_row_staged() -> ModelIr {
    let mut builder = ModelBuilder::new("corpus-latin-square-4-fixed-first-row-staged");
    for row in 0..4 {
        for column in 0..4 {
            builder.add_enumerated_integer(latin_cell(row, column), vec![0, 1, 2, 3]);
        }
    }
    for row in 0..4 {
        builder.add_all_different((0..4).map(|column| latin_cell(row, column)));
    }
    for (column, symbol) in [0, 1, 2, 3].into_iter().enumerate() {
        builder.add_all_different((0..4).map(|row| latin_cell(row, column)));
        builder.add_equals_constant(latin_cell(0, column), symbol);
    }
    finish(builder)
}

fn finish(builder: ModelBuilder) -> ModelIr {
    let Ok(model) = builder.finish() else {
        panic!("expected corpus model to validate");
    };
    model
}

fn assert_public_cp_assignment(report: &SolveReport, model: &CpModel, case_id: &str) {
    let Some(SolveAssignment::ExactCp(assignment)) = report.assignment.as_ref() else {
        panic!("{case_id} should emit a public finite-domain assignment");
    };
    assert_eq!(assignment.values.len(), model.variables.len(), "{case_id}");
    let check = check_cp_assignment(model, assignment, format!("{case_id}/public"));
    assert!(
        check.valid,
        "{case_id} public checker failures: {:?}",
        check.failures
    );
}

fn latin_cell(row: usize, column: usize) -> EntityId {
    EntityId::new(format!("latin:{row}:{column}"))
}

fn graph_node(node: &str) -> EntityId {
    EntityId::new(format!("graph-node:{node}"))
}

fn add_edge(builder: &mut ModelBuilder, left: &str, right: &str) {
    builder.add_not_equal(graph_node(left), graph_node(right));
}

fn pigeon(index: usize) -> EntityId {
    EntityId::new(format!("pigeon:{index}:hole"))
}

fn oracle_options(max_assignments: u64) -> Option<CpOracleOptions> {
    NonZeroU64::new(max_assignments).map(CpOracleOptions::assignment_limit)
}
