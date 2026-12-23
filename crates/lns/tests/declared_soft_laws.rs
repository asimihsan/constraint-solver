// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of the declared layer's soft seam, and of declarations the
//! earlier suites never stressed: multiple variable batches with
//! different domains, and constraint scopes above arity two.
//!
//! The fixture is a deliberately mixed micro-declaration: one batch of
//! two ternary variables, one batch of two binary variables, an
//! arity-three constraint spanning the batches, a cross-batch pair, and
//! a unary — every count below is hand-computed against it. The quality
//! is a two-term lexicographic type whose field order is the
//! preference; the dominance laws run through the engine's real
//! acceptance path with the rejection-geometry discipline (the
//! subordinate term's gain exceeds the dominant term's loss in raw
//! units, so a weighted sum would invert the verdict).

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

mod support;

use std::num::NonZeroU64;

use constraint_solver_lns::{
    AcceptancePolicy, ConflictedK, CountedWork, CspProblem, DeclaredEvaluationAllowance,
    DeclaredValidationAllowance, DeclaredWorkSpec, DestroySchedule, DestroySize, DeterministicRng,
    Engine, Evaluation as _, EvaluationContext, IterationBudget, LnsProposer,
    MinConflictsProblem as _, MinConflictsRepair, NoQuality, NoopRecorder, Observers,
    PhaseWorkBudget, PhaseWorkBudgetComponents, Problem as _, RandomK, ReproducibleRng as _,
    RunSequence, StoppingRule, VariableId,
};

use support::solve_declared_for_tests;

/// The declared quality: worst-case spread strictly dominates the
/// tally — the field order *is* the preference, through derived `Ord`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct MicroQuality {
    spread: u32,
    tally: u32,
}

fn soft_phase_work_budget(
    iterations: u64,
    decisions: u64,
    constraints: u64,
) -> PhaseWorkBudget<DeclaredWorkSpec> {
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(iterations.saturating_mul(16)),
        realization: CountedWork(iterations.saturating_mul(16)),
        repair_construction: CountedWork(iterations.saturating_mul(16)),
        backend: CountedWork(iterations.saturating_mul(16)),
        materialization: CountedWork(iterations.saturating_mul(16)),
        evaluation: DeclaredEvaluationAllowance {
            evaluations: iterations,
            constraint_tests: iterations.saturating_mul(constraints),
            soft_objective_evaluations: iterations,
        },
        validation: DeclaredValidationAllowance {
            validations: iterations,
            decisions: iterations.saturating_mul(decisions),
            constraint_tests: iterations.saturating_mul(constraints),
            soft_objective_evaluations: iterations,
            evaluation_comparisons: iterations,
        },
    })
}

/// The mixed micro-declaration. Batch A: two variables over `[0, 1, 2]`;
/// batch B: two variables over `[0, 1]`. Constraints:
///
/// - `c0` (arity 3, spans batches): `A0 + A1 + B0` must be even;
/// - `c1` (pair, spans batches): `A1 != B1`;
/// - `c2` (unary): `B0 == 0`.
///
/// Quality: `spread` = the largest value assigned anywhere (a worst-case
/// term), `tally` = the sum of all assigned values.
fn micro() -> (CspProblem<u8, MicroQuality>, Vec<VariableId>) {
    let mut problem = CspProblem::new();
    let batch_a = problem.variables(2, vec![0_u8, 1, 2]);
    let batch_b = problem.variables(2, vec![0_u8, 1]);
    let a0 = batch_a[0];
    let a1 = batch_a[1];
    let b0 = batch_b[0];
    let b1 = batch_b[1];
    problem.constraint(vec![a0, a1, b0], |values| {
        matches!(values, [x, y, z] if (u32::from(*x) + u32::from(*y) + u32::from(*z)).is_multiple_of(2))
    });
    problem.constraint(vec![a1, b1], |values| matches!(values, [x, y] if x != y));
    problem.constraint(vec![b0], |values| matches!(values, [z] if *z == 0));
    let with_objective = problem.soft_objective(|state: &[u8]| MicroQuality {
        spread: state.iter().copied().map(u32::from).max().unwrap_or(0),
        tally: state.iter().copied().map(u32::from).sum(),
    });
    (with_objective, vec![a0, a1, b0, b1])
}

fn run_soft(
    problem: CspProblem<u8, MicroQuality>,
    initial: Vec<u8>,
    iterations: u64,
    rng: DeterministicRng,
) -> constraint_solver_lns::TerminalResult<
    &'static str,
    CspProblem<u8, MicroQuality>,
    DestroySchedule,
    NoopRecorder,
> {
    let repair = MinConflictsRepair::new(RandomK);
    let workspace = <MinConflictsRepair<RandomK> as constraint_solver_lns::Repair<
        CspProblem<u8, MicroQuality>,
    >>::new_workspace(&repair);
    let proposer = LnsProposer::new(repair, workspace);
    let phase_work_budget = soft_phase_work_budget(iterations, 4, 3);
    let mut runs = RunSequence::new();
    Engine::builder()
        .started(runs.start_run("declared soft law"))
        .problem(problem)
        .proposer(proposer)
        .observers(Observers::new(
            DestroySchedule::fixed(support::destroy_size(2)),
            NoopRecorder,
        ))
        .initial(initial)
        .budget(IterationBudget::iterations(
            NonZeroU64::new(iterations).expect("nonzero law budget"),
        ))
        .phase_work_budget(phase_work_budget)
        .rng(rng)
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::late_acceptance(
            std::num::NonZeroUsize::new(5).expect("nonzero history"),
        ))
        .build()
        .run_to_terminal()
}

/// The law: the declared objective reaches the score, and the ranking is
/// live — two equally feasible states order by quality, not by identity.
#[test]
fn the_soft_objective_reaches_the_score() {
    let (problem, _ids) = micro();
    // Both states satisfy all three constraints (sums 0 and 2 are even,
    // A1 != B1, B0 == 0), so feasibility ties and quality decides.
    let calm = vec![0_u8, 0, 0, 1];
    let spread = vec![0_u8, 2, 0, 1];
    let calm_score = problem
        .evaluate_with_work(&calm, EvaluationContext::RunSetup)
        .0
        .score();
    let spread_score = problem
        .evaluate_with_work(&spread, EvaluationContext::RunSetup)
        .0
        .score();
    assert_eq!(calm_score.violations().get(), 0);
    assert_eq!(spread_score.violations().get(), 0);
    assert_eq!(
        *calm_score.quality(),
        MicroQuality {
            spread: 1,
            tally: 1
        }
    );
    assert_eq!(
        *spread_score.quality(),
        MicroQuality {
            spread: 2,
            tally: 3
        }
    );
    assert!(
        calm_score < spread_score,
        "lower quality wins among feasible states"
    );
}

/// The law: a problem without a declared objective scores `NoQuality` —
/// the default type is the hard-constraints-only problem, and the solve
/// entry still accepts it unchanged (the boundary of the soft seam).
#[test]
fn a_problem_without_an_objective_scores_no_quality() {
    let mut problem = CspProblem::new();
    let ids = problem.variables(2, vec![0_u8, 1]);
    problem.constraint(ids, |values| matches!(values, [x, y] if x != y));
    let (evaluation, _) = problem.evaluate_with_work(&vec![0_u8, 0], EvaluationContext::RunSetup);
    assert_eq!(*evaluation.score().quality(), NoQuality);

    let phase_work_budget = soft_phase_work_budget(50, 2, 1);

    let report = solve_declared_for_tests()
        .configuration("hard problem boundary law")
        .problem(problem)
        .selector(ConflictedK)
        .destroy(DestroySchedule::fixed(DestroySize::new(
            std::num::NonZeroUsize::new(1).expect("nonzero"),
        )))
        .budget(NonZeroU64::new(50).expect("nonzero"))
        .phase_work_budget(phase_work_budget)
        .maybe_stagnation(None)
        .maybe_probe_meter(None)
        .maybe_acceptance(None)
        .recorder(constraint_solver_lns::NoopRecorder)
        .rng(&DeterministicRng::new(3))
        .call();
    assert!(report.best.evaluation().conflicts().is_empty());
}

/// The law: incidence is exact across batches and above arity two — the
/// evaluation's derived incidence and the counting probe agree with the
/// hand-computed counts for every variable, on a state chosen so no two
/// variables tie.
#[test]
fn incidence_spans_batches_and_arities() {
    let (problem, ids) = micro();
    // State [1, 1, 1, 1]: c0 (1+1+1 = 3, odd) VIOLATED; c1 (1 == 1)
    // VIOLATED; c2 (B0 == 1) VIOLATED.
    // Hand-computed incidence: A0 -> {c0} = 1; A1 -> {c0, c1} = 2;
    // B0 -> {c0, c2} = 2; B1 -> {c1} = 1.
    let state = vec![1_u8, 1, 1, 1];
    let (evaluation, _) = problem.evaluate_with_work(&state, EvaluationContext::RunSetup);
    assert_eq!(evaluation.conflicts().len(), 3);

    let expected = [1_u32, 2, 2, 1];
    let mut scratch = Vec::new();
    for (variable, want) in ids.iter().zip(expected) {
        assert_eq!(
            problem.conflicts_incident_to(&state, *variable, &mut scratch),
            want,
            "probe incidence for {variable:?}"
        );
        assert_eq!(
            evaluation.conflicts().incidence(*variable),
            want,
            "evaluation incidence for {variable:?}"
        );
    }
}

/// The law: menus are the per-batch domains — a binary-batch variable
/// never offers a ternary value, and vice versa.
#[test]
fn menus_are_the_per_batch_domains() {
    let (problem, ids) = micro();
    let state = vec![0_u8, 0, 0, 0];
    let mut menu = Vec::new();
    problem.candidates(&state, ids[1], &mut menu);
    assert_eq!(menu, vec![0, 1, 2]);
    menu.clear();
    problem.candidates(&state, ids[3], &mut menu);
    assert_eq!(menu, vec![0, 1]);
}

/// The law: every random assignment and every searched state respects
/// its variable's declared domain — across a whole quality-bearing LNS
/// run, no binary-batch slot ever holds a ternary-only value.
#[test]
fn searched_states_respect_per_batch_domains() {
    let (problem, _ids) = micro();
    let root = DeterministicRng::new(11);
    let mut init_rng = root.fork("initial-assignment");
    let initial = problem.random_assignment(&mut init_rng);
    let report = run_soft(problem, initial, 200, root.fork("search"));
    for state in [report.best.state(), report.current.state()] {
        assert!(state[0] <= 2 && state[1] <= 2, "ternary batch in range");
        assert!(state[2] <= 1 && state[3] <= 1, "binary batch in range");
    }
}

/// The law: the whole declared path — per-batch domains, cross-batch
/// n-ary constraints, declared quality — reaches the exhaustively
/// verified optimum through a real quality-bearing run: late acceptance
/// walks the quality plateau greedy cannot, and the terminal best equals
/// the brute-force optimum over all 36 total assignments.
#[test]
fn the_declared_path_reaches_the_exhaustive_optimum() {
    let (problem, _ids) = micro();
    // Brute-force ground truth over 3 * 3 * 2 * 2 assignments.
    let mut optimum: Option<(u32, MicroQuality)> = None;
    for a0 in 0_u8..3 {
        for a1 in 0_u8..3 {
            for b0 in 0_u8..2 {
                for b1 in 0_u8..2 {
                    let state = vec![a0, a1, b0, b1];
                    let (reference, _) = micro();
                    let (evaluation, _) =
                        reference.evaluate_with_work(&state, EvaluationContext::RunSetup);
                    let key = (
                        evaluation.score().violations().get(),
                        *evaluation.score().quality(),
                    );
                    if optimum.is_none() || Some(key) < optimum {
                        optimum = Some(key);
                    }
                }
            }
        }
    }
    let ground_truth = optimum.expect("the enumeration is non-empty");
    assert_eq!(
        ground_truth,
        (
            0,
            MicroQuality {
                spread: 1,
                tally: 1
            }
        ),
        "the hand-derived optimum: [0, 0, 0, 1] and its symmetric twins"
    );

    let root = DeterministicRng::new(29);
    let mut init_rng = root.fork("initial-assignment");
    let initial = problem.random_assignment(&mut init_rng);
    let report = run_soft(problem, initial, 400, root.fork("search"));
    let best = report.best.evaluation();
    assert_eq!(
        (best.score().violations().get(), *best.score().quality()),
        ground_truth,
        "the search reaches the enumerated optimum"
    );
}
