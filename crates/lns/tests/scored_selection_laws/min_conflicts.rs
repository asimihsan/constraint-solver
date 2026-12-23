// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Direct outcome laws for the generic scored min-conflicts repair bridge.

use constraint_solver_lns::{
    CspProblem, DeclaredAction, DeterministicRng, OrderedValues, Repair, RepairContext,
    RepairResult, RunSetupEvaluation, ScoredMinConflictsRepair, VariableId, VariableScoreRow,
};

use super::{Script, ScriptedScorer, destroy, ready};

fn repair_once(script: Script, destroy_count: usize) -> RepairResult<CspProblem<u8>> {
    let mut problem = CspProblem::new();
    let variables = problem.variables(2, vec![0_u8, 1]);
    problem.constraint(
        variables,
        |values| matches!(values, [left, right] if left != right),
    );
    let current = RunSetupEvaluation::evaluate(&problem, vec![0_u8, 0])
        .into_parts()
        .0;
    let destroy = destroy(destroy_count);
    let requested = OrderedValues::singleton(DeclaredAction { destroy });
    let repair = ScoredMinConflictsRepair::new(ready(ScriptedScorer {
        script,
        calls: std::cell::Cell::new(0),
    }));
    let mut workspace =
        <ScoredMinConflictsRepair<ScriptedScorer> as Repair<CspProblem<u8>>>::new_workspace(
            &repair,
        );
    let mut rng = DeterministicRng::new(29);
    repair.repair(
        RepairContext {
            problem: &problem,
            current: &current,
            destroy,
            requested: &requested,
            rng: &mut rng,
        },
        &mut workspace,
    )
}

#[test]
fn selected_scores_reach_the_shared_min_conflicts_backend() {
    let outcome = repair_once(
        Script::Scores(vec![
            VariableScoreRow::new(VariableId(0), 0.0),
            VariableScoreRow::new(VariableId(1), 1.0),
        ]),
        1,
    );
    assert!(matches!(outcome, RepairResult::Candidate { .. }));
}

#[test]
fn scorer_abstention_maps_to_an_accounted_realization_pass() {
    let outcome = repair_once(Script::Abstain("low confidence"), 1);
    assert!(matches!(outcome, RepairResult::RealizationPassed { .. }));
}

#[test]
fn scorer_failure_maps_to_an_accounted_realization_failure() {
    let outcome = repair_once(Script::Fail("scorer failed"), 1);
    assert!(matches!(outcome, RepairResult::RealizationFailed { .. }));
}

#[test]
fn undersized_legal_domain_maps_to_realization_unavailable() {
    let outcome = repair_once(Script::Scores(Vec::new()), 3);
    assert!(matches!(
        outcome,
        RepairResult::RealizationUnavailable { .. }
    ));
}
