// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://www.mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws for the caller-defined, lifecycle-observing destroy-set selection seam.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding uses known non-zero constants and inspects expected panics"
)]

use std::any::Any;
use std::num::NonZeroU64;
use std::panic::{AssertUnwindSafe, catch_unwind};

use constraint_solver_lns::{
    CountedWork, CspProblem, DeclaredAction, DeclaredEvaluationAllowance,
    DeclaredValidationAllowance, DestroySchedule, DestroySize, DeterministicRng, EvaluatedState,
    LegalVariables, MinConflictsRepair, MinConflictsWorkspace, OrderedValues, PhaseWorkBudget,
    PhaseWorkBudgetComponents, ProbeMeter, Repair as _, RepairResult, RunSetupEvaluation,
    SelectFreed, TerminalCause, VariableId,
};

mod support;

use support::{destroy_size, solve_declared_for_tests};

#[derive(Clone, Copy)]
enum InvalidSelection {
    TooMany,
    Duplicate,
    OutOfRange,
    Empty,
}

impl SelectFreed<CspProblem<u8>> for InvalidSelection {
    type Workspace = ();

    fn select(
        &self,
        _problem: &CspProblem<u8>,
        _current: &EvaluatedState<CspProblem<u8>>,
        _legal: LegalVariables<'_>,
        _destroy: DestroySize,
        _rng: &mut DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        match self {
            Self::TooMany => selected.extend([VariableId(0), VariableId(1)]),
            Self::Duplicate => selected.extend([VariableId(0), VariableId(0)]),
            Self::OutOfRange => selected.push(VariableId(2)),
            Self::Empty => {}
        }
    }
}

fn two_variable_problem() -> CspProblem<u8> {
    let mut problem = CspProblem::new();
    let variables = problem.variables(2, vec![0, 1]);
    problem.constraint(
        variables,
        |values| matches!(values, [left, right] if left != right),
    );
    problem
}

fn panic_message(payload: &(dyn Any + Send)) -> &str {
    if let Some(message) = payload.downcast_ref::<String>() {
        message
    } else if let Some(message) = payload.downcast_ref::<&'static str>() {
        message
    } else {
        "non-string panic payload"
    }
}

fn invalid_selection_panics_before_probes(
    selector: InvalidSelection,
    destroy: DestroySize,
) -> String {
    let problem = two_variable_problem();
    let setup = RunSetupEvaluation::evaluate(&problem, vec![0, 0]);
    let current = setup.evaluated();
    let meter = ProbeMeter::new();
    let repair = MinConflictsRepair::new(selector).metered(meter.clone());
    let mut workspace: MinConflictsWorkspace<(), u8> = repair.new_workspace();
    let mut rng = DeterministicRng::new(5);
    let requested = OrderedValues::singleton(DeclaredAction { destroy });
    let result = catch_unwind(AssertUnwindSafe(|| {
        repair.repair(
            constraint_solver_lns::RepairContext {
                problem: &problem,
                current,
                destroy,
                requested: &requested,
                rng: &mut rng,
            },
            &mut workspace,
        )
    }));
    let Some(failure) = result.err() else {
        return "invalid selector did not fail at the repair boundary".to_owned();
    };
    assert_eq!(meter.probes(), 0, "validation precedes candidate probes");
    panic_message(failure.as_ref()).to_owned()
}

#[test]
fn selector_cannot_exceed_the_clamped_destroy_size() {
    let message =
        invalid_selection_panics_before_probes(InvalidSelection::TooMany, destroy_size(1));
    assert!(
        message.contains(
            "selector selected 2 variables, maximum is 1 for destroy 1 and state length 2"
        )
    );
}

#[test]
fn selector_cannot_repeat_a_variable() {
    let message =
        invalid_selection_panics_before_probes(InvalidSelection::Duplicate, destroy_size(2));
    assert!(message.contains("selector output repeats variable id 0 at position 1"));
}

#[test]
fn selector_cannot_name_a_variable_outside_the_state() {
    let message =
        invalid_selection_panics_before_probes(InvalidSelection::OutOfRange, destroy_size(1));
    assert!(
        message.contains("selector output at position 0 has variable id 2 outside state length 2")
    );
}

#[test]
fn empty_selector_result_is_an_executed_realization_failure() {
    let problem = two_variable_problem();
    let setup = RunSetupEvaluation::evaluate(&problem, vec![0, 0]);
    let current = setup.evaluated();
    let meter = ProbeMeter::new();
    let mut rng = DeterministicRng::new(5);
    let repair = MinConflictsRepair::new(InvalidSelection::Empty).metered(meter.clone());
    let mut workspace: MinConflictsWorkspace<(), u8> = repair.new_workspace();
    let destroy = destroy_size(1);
    let requested = OrderedValues::singleton(DeclaredAction { destroy });
    let proposal = repair.repair(
        constraint_solver_lns::RepairContext {
            problem: &problem,
            current,
            destroy,
            requested: &requested,
            rng: &mut rng,
        },
        &mut workspace,
    );
    assert!(matches!(proposal, RepairResult::RealizationFailed { .. }));
    assert_eq!(meter.probes(), 0);
}

/// A downstream-defined selector: no kernel enum variant or adapter is needed.
struct FirstVariable;

impl SelectFreed<CspProblem<u8>> for FirstVariable {
    type Workspace = ();

    fn select(
        &self,
        _problem: &CspProblem<u8>,
        _current: &EvaluatedState<CspProblem<u8>>,
        _legal: LegalVariables<'_>,
        _destroy: DestroySize,
        _rng: &mut DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        selected.push(VariableId(0));
    }
}

#[test]
fn external_selector_composes_through_the_public_solve_facade() {
    let mut problem = CspProblem::new();
    let variable = problem.variables(1, vec![0_u8, 1])[0];
    problem.constraint(vec![variable], |_values| false);
    let phase_work_budget = PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(8),
        realization: CountedWork(8),
        repair_construction: CountedWork(8),
        backend: CountedWork(8),
        materialization: CountedWork(8),
        evaluation: DeclaredEvaluationAllowance {
            evaluations: 2,
            constraint_tests: 2,
            soft_objective_evaluations: 2,
        },
        validation: DeclaredValidationAllowance {
            validations: 2,
            decisions: 2,
            constraint_tests: 2,
            soft_objective_evaluations: 2,
            evaluation_comparisons: 2,
        },
    });
    let report = solve_declared_for_tests()
        .configuration("external selector composition")
        .problem(problem)
        .selector(FirstVariable)
        .destroy(DestroySchedule::fixed(destroy_size(1)))
        .budget(NonZeroU64::new(2).expect("law budget is non-zero"))
        .phase_work_budget(phase_work_budget)
        .maybe_stagnation(None)
        .maybe_probe_meter(None)
        .maybe_acceptance(None)
        .recorder(constraint_solver_lns::NoopRecorder)
        .rng(&DeterministicRng::new(11))
        .call();
    assert!(matches!(report.cause, TerminalCause::BudgetExhausted));
    assert_eq!(report.iterations, 2);
}
