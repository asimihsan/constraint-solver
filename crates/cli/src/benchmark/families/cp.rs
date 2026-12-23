// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Finite-domain CP quick benchmark cases.

use constraint_solver_core::{
    CheckerStatus, ConstraintBackend as _, CpModel, CpSolveBudget, CpSolveStatus, EntityId,
    ModelBuilder, ModelIr, SmallFiniteDomainBackend, check_cp_assignment,
};

use super::{BenchmarkCaseOutcome, BenchmarkError, expected_status_from_cp, proof_status_from_cp};

pub(crate) fn tiny_basics() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let mut builder = ModelBuilder::new("quick-tiny-cp-basics");
    builder
        .add_enumerated_integer("tiny:x", vec![0, 1, 2])
        .add_enumerated_integer("tiny:y", vec![0, 1, 2])
        .add_equals_constant("tiny:x", 1)
        .add_not_equal("tiny:x", "tiny:y")
        .add_minimize_abs("tiny:y", 2, 1, "tiny-target:y", "prefer y = 2");
    run_cp_case(CpQuickCase {
        id: "tiny-cp/basics",
        model: finish(builder)?,
        assignment_limit: 9,
    })
}

pub(crate) fn latin_square_3_fixed_first_row() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let mut builder = ModelBuilder::new("quick-latin-square-3-fixed-first-row");
    for row in 0..3 {
        for column in 0..3 {
            builder.add_enumerated_integer(latin_cell(row, column), vec![0, 1, 2]);
        }
    }
    for row in 0..3 {
        builder.add_all_different((0..3).map(|column| latin_cell(row, column)));
    }
    for (column, symbol) in [0, 1, 2].into_iter().enumerate() {
        builder
            .add_all_different((0..3).map(|row| latin_cell(row, column)))
            .add_equals_constant(latin_cell(0, column), symbol);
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
    run_cp_case(CpQuickCase {
        id: "latin-square/3-fixed-first-row",
        model: finish(builder)?,
        assignment_limit: 20_000,
    })
}

pub(crate) fn graph_coloring_triangle_three_colors() -> Result<BenchmarkCaseOutcome, BenchmarkError>
{
    let mut builder = ModelBuilder::new("quick-graph-coloring-triangle-3");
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
    run_cp_case(CpQuickCase {
        id: "graph-coloring/triangle-3-colors",
        model: finish(builder)?,
        assignment_limit: 32,
    })
}

pub(crate) fn graph_coloring_triangle_two_colors_unsat()
-> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let mut builder = ModelBuilder::new("quick-graph-coloring-triangle-2-unsat");
    for node in ["a", "b", "c"] {
        builder.add_enumerated_integer(graph_node(node), vec![0, 1]);
    }
    add_edge(&mut builder, "a", "b");
    add_edge(&mut builder, "b", "c");
    add_edge(&mut builder, "a", "c");
    run_cp_case(CpQuickCase {
        id: "graph-coloring/triangle-2-colors-unsat",
        model: finish(builder)?,
        assignment_limit: 8,
    })
}

pub(crate) fn pigeonhole_three_into_two_unsat() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let mut builder = ModelBuilder::new("quick-pigeonhole-3-into-2-unsat");
    for pigeon_index in 0..3 {
        builder.add_enumerated_integer(pigeon(pigeon_index), vec![0, 1]);
    }
    builder.add_all_different((0..3).map(pigeon));
    run_cp_case(CpQuickCase {
        id: "pigeonhole/3-into-2-unsat",
        model: finish(builder)?,
        assignment_limit: 8,
    })
}

pub(crate) fn pigeonhole_two_into_two_control() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let mut builder = ModelBuilder::new("quick-pigeonhole-2-into-2-control");
    for pigeon_index in 0..2 {
        builder.add_enumerated_integer(pigeon(pigeon_index), vec![0, 1]);
    }
    builder
        .add_all_different((0..2).map(pigeon))
        .add_minimize_abs(pigeon(0), 0, 1, "pigeon-target:0", "first pigeon target")
        .add_minimize_abs(pigeon(1), 1, 1, "pigeon-target:1", "second pigeon target");
    run_cp_case(CpQuickCase {
        id: "pigeonhole/2-into-2-control",
        model: finish(builder)?,
        assignment_limit: 4,
    })
}

struct CpQuickCase {
    id: &'static str,
    model: ModelIr,
    assignment_limit: u64,
}

fn run_cp_case(case: CpQuickCase) -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let lowering = case.model.lower_to_cp_model().map_err(|error| {
        BenchmarkError::Execution(format!("{} failed CP lowering: {error:?}", case.id))
    })?;
    let report = SmallFiniteDomainBackend.solve(
        &lowering.model,
        CpSolveBudget::assignment_limit(case.assignment_limit),
    );
    let checker_status = check_report_assignment(case.id, &lowering.model, &report);
    Ok(BenchmarkCaseOutcome::checked(
        expected_status_from_cp(&report.status()),
        report
            .score()
            .and_then(|score| super::objective_value(&score.score)),
        proof_status_from_cp(&report.status()),
        checker_status,
    ))
}

fn check_report_assignment(
    case_id: &str,
    model: &CpModel,
    report: &constraint_solver_core::CpSolveReport,
) -> CheckerStatus {
    match (report.status(), report.assignment()) {
        (CpSolveStatus::Optimal | CpSolveStatus::Feasible, Some(assignment)) => {
            let check = check_cp_assignment(model, assignment, case_id);
            CheckerStatus::from_failure_count(check.failures.len())
        }
        (CpSolveStatus::Infeasible, None) => CheckerStatus::Valid,
        _other => CheckerStatus::Invalid { failure_count: 1 },
    }
}

fn finish(builder: ModelBuilder) -> Result<ModelIr, BenchmarkError> {
    builder.finish().map_err(|error| {
        BenchmarkError::Execution(format!("invalid CP benchmark model: {error:?}"))
    })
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
