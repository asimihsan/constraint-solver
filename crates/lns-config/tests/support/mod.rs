// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared fixture for the configuration-law tests: the declared
//! six-queens instance and nonzero helpers.

#![allow(
    clippy::definition_in_module_root,
    reason = "shared integration-test fixture roots expose one reusable helper API"
)]
#![allow(
    clippy::expect_used,
    reason = "law-test scaffolding fails loudly when it is itself invalid"
)]
#![allow(
    dead_code,
    reason = "each tests/*.rs binary compiles this module and uses its own subset"
)]
#![allow(
    clippy::redundant_pub_crate,
    reason = "`pub` here trips unreachable_pub in the test-binary root; \
              pub(crate) is the reachable maximum"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_lns::{
    AcceptancePolicy, CspProblem, DeclaredWorkSpec, DestroySchedule, DestroySize, DeterministicRng,
    Engine, IterationBudget, LifecycleEvent, LnsProposer, MinConflictsRepair, Observers,
    PhaseWorkBudget, RecordingRecorder, Repair as _, ReproducibleRng as _, RetentionPolicy,
    RunSequence, SelectFreed, StoppingRule, TerminalResult,
};
use constraint_solver_lns_config::{
    BackendAllowanceConfig, EvaluationAllowanceConfig, MaterializationAllowanceConfig,
    PhaseWorkConfig, RealizationAllowanceConfig, RepairConstructionAllowanceConfig,
    ResolvedDeclaredRunConfig, SearchConfig, SelectionAllowanceConfig, TerminationConfig,
    ValidationAllowanceConfig, solve_declared,
};

pub(crate) struct ConfiguredReplay {
    events: Vec<LifecycleEvent<ResolvedDeclaredRunConfig, CspProblem<u8>>>,
    rng: deterministic_rng::RngEvidence,
}

pub(crate) struct DirectSolveRequest<'rng, S> {
    configuration: ResolvedDeclaredRunConfig,
    problem: CspProblem<u8>,
    selector: S,
    destroy: DestroySchedule,
    acceptance: AcceptancePolicy,
    rng: &'rng DeterministicRng,
}

impl<'rng, S> DirectSolveRequest<'rng, S> {
    pub(crate) const fn new(
        configuration: ResolvedDeclaredRunConfig,
        problem: CspProblem<u8>,
        selector: S,
        destroy: DestroySchedule,
        acceptance: AcceptancePolicy,
        rng: &'rng DeterministicRng,
    ) -> Self {
        Self {
            configuration,
            problem,
            selector,
            destroy,
            acceptance,
            rng,
        }
    }
}

type DirectTerminalResult = TerminalResult<
    ResolvedDeclaredRunConfig,
    CspProblem<u8>,
    DestroySchedule,
    RecordingRecorder<ResolvedDeclaredRunConfig, CspProblem<u8>>,
>;

pub(crate) fn solve_direct<S>(request: DirectSolveRequest<'_, S>) -> DirectTerminalResult
where
    S: SelectFreed<CspProblem<u8>>,
{
    let DirectSolveRequest {
        configuration,
        problem,
        selector,
        destroy,
        acceptance,
        rng,
    } = request;
    let mut init_rng = rng.fork("initial-assignment");
    let initial = problem.random_assignment(&mut init_rng);
    let mut stopping = StoppingRule::none();
    if configuration.termination == TerminationConfig::FirstFeasible {
        stopping = stopping.with_feasibility_target();
    }
    if let Some(bound) = configuration.stagnation {
        stopping = stopping.with_stagnation(bound);
    }
    let repair = MinConflictsRepair::new(selector);
    let workspace = repair.new_workspace();
    let proposer = LnsProposer::new(repair, workspace);
    let mut runs = RunSequence::new();
    let budget = configuration.budget_iterations;
    let phase_work_budget: PhaseWorkBudget<DeclaredWorkSpec> = configuration.phase_work.clone();
    Engine::builder()
        .started(runs.start_run(configuration))
        .problem(problem)
        .proposer(proposer)
        .observers(Observers::new(destroy, RecordingRecorder::default()))
        .initial(initial)
        .budget(IterationBudget::iterations(budget))
        .phase_work_budget(phase_work_budget)
        .rng(rng.fork("search"))
        .stopping(stopping)
        .acceptance(acceptance)
        .build()
        .run_to_terminal()
}

impl ConfiguredReplay {
    pub(crate) fn events(&self) -> &[LifecycleEvent<ResolvedDeclaredRunConfig, CspProblem<u8>>] {
        &self.events
    }

    pub(crate) const fn rng(&self) -> &deterministic_rng::RngEvidence {
        &self.rng
    }
}

pub(crate) fn assert_configured_replays_direct(
    config: &SearchConfig,
    selector: impl SelectFreed<CspProblem<u8>>,
    rng: &DeterministicRng,
) -> ConfiguredReplay {
    let mut configured_runs = RunSequence::new();
    let configured = solve_declared()
        .config(config.clone())
        .problem(six_queens())
        .rng(rng)
        .runs(&mut configured_runs)
        .maybe_retention(Some(RetentionPolicy::Full))
        .call()
        .expect("six queens has a non-zero variable count")
        .run_to_terminal();

    let direct_problem = six_queens();
    let resolved = config
        .resolve_with_retention(&direct_problem, RetentionPolicy::Full)
        .expect("six queens has a non-zero variable count");
    let direct = solve_direct(DirectSolveRequest::new(
        resolved,
        direct_problem,
        selector,
        DestroySchedule::fixed(DestroySize::new(nonzero_usize(2))),
        AcceptancePolicy::greedy(),
        rng,
    ));

    assert_eq!(
        configured.recorder().events(),
        direct.recorder().events(),
        "configured selection must emit the direct policy's events"
    );
    assert_eq!(
        configured.cause, direct.cause,
        "configured selection must terminate for the direct policy's cause"
    );
    assert_eq!(
        configured.rng, direct.rng,
        "configured selection must consume the direct policy's RNG stream"
    );
    ConfiguredReplay {
        events: configured.recorder().events().to_vec(),
        rng: configured.rng,
    }
}

/// Six-queens, declared inline: enough structure for greedy acceptance
/// and late acceptance to diverge observably within a small budget.
///
/// Deliberately mirrors the `n_queens` declaration in
/// `examples/lns-nqueens-declared`, despecialized to one size: examples
/// depend on crates and never the reverse, so this crate's laws cannot
/// import the example's fixture.
pub(crate) fn six_queens() -> CspProblem<u8> {
    let mut problem = CspProblem::new();
    let columns = problem.variables(6, (0..6).collect());
    for (left, left_id) in columns.iter().enumerate() {
        for (gap, right_id) in columns.iter().enumerate().skip(left + 1) {
            let column_gap = u8::try_from(gap - left).expect("six columns fit in u8");
            problem.constraint(vec![*left_id, *right_id], move |rows| {
                matches!(
                    rows,
                    [left_row, right_row]
                        if left_row != right_row
                            && u8::abs_diff(*left_row, *right_row) != column_gap
                )
            });
        }
    }
    problem
}

pub(crate) fn nonzero_u64(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).expect("law fixtures use nonzero values")
}

pub(crate) fn resolve_full(
    config: &SearchConfig,
    problem: &CspProblem<u8>,
) -> ResolvedDeclaredRunConfig {
    config
        .resolve_with_retention(problem, RetentionPolicy::Full)
        .expect("six queens has a non-zero variable count")
}

pub(crate) fn nonzero_usize(value: usize) -> NonZeroUsize {
    NonZeroUsize::new(value).expect("law fixtures use nonzero values")
}

/// Explicit phase allowances shared by configuration laws.
///
/// The values are intentionally independent of the iteration horizon: these
/// fixtures test routing and serialization, not a universal work policy.
pub(crate) fn phase_work_config() -> PhaseWorkConfig {
    let producer = NonZeroU64::new(100_000).expect("fixture allowance is nonzero");
    PhaseWorkConfig::builder()
        .selection(SelectionAllowanceConfig::new(producer))
        .realization(RealizationAllowanceConfig::new(producer))
        .repair_construction(RepairConstructionAllowanceConfig::new(producer))
        .backend(BackendAllowanceConfig::new(producer))
        .materialization(MaterializationAllowanceConfig::new(producer))
        .evaluation(EvaluationAllowanceConfig {
            evaluations: NonZeroU64::new(10_000).expect("fixture allowance is nonzero"),
            constraint_tests: NonZeroU64::new(100_000).expect("fixture allowance is nonzero"),
            soft_objective_evaluations: NonZeroU64::new(10_000)
                .expect("fixture allowance is nonzero"),
        })
        .validation(ValidationAllowanceConfig {
            validations: NonZeroU64::new(10_000).expect("fixture allowance is nonzero"),
            decisions: NonZeroU64::new(100_000).expect("fixture allowance is nonzero"),
            constraint_tests: NonZeroU64::new(100_000).expect("fixture allowance is nonzero"),
            soft_objective_evaluations: NonZeroU64::new(10_000)
                .expect("fixture allowance is nonzero"),
            evaluation_comparisons: NonZeroU64::new(10_000).expect("fixture allowance is nonzero"),
        })
        .build()
}

pub(crate) fn base_search_config() -> SearchConfig {
    SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(constraint_solver_lns_config::DestroyConfig::Fixed {
            size: nonzero_usize(2),
        })
        .freed(constraint_solver_lns_config::FreedConfig::RandomK)
        .phase_work(phase_work_config())
        .build()
}

/// TOML spelling used by parse-boundary fixtures.
pub(crate) const PHASE_WORK_TOML: &str = "\n[phase_work]\nselection = 100000\nrealization = 100000\nrepair_construction = 100000\nbackend = 100000\nmaterialization = 100000\n\n[phase_work.evaluation]\nevaluations = 10000\nconstraint_tests = 100000\nsoft_objective_evaluations = 10000\n\n[phase_work.validation]\nvalidations = 10000\ndecisions = 100000\nconstraint_tests = 100000\nsoft_objective_evaluations = 10000\nevaluation_comparisons = 10000\n";
