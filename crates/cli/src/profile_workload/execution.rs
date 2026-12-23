// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Prepared registered workloads and readable terminal results.

use constraint_solver_example_lns_employee_scheduling::{
    ScheduleQuality, Shift, schedule_problem, two_week_instance,
};
use constraint_solver_example_lns_graph_coloring::{
    ColourRunProblem as _, GraphColouring, instances,
};
use constraint_solver_example_lns_nqueens_permutation::{
    PermutationNQueens, RepermuteColumns, permutation_phase_work_budget, random_permutation,
};
use constraint_solver_lns::{
    AcceptancePolicy, CountedWork, DeclaredEvaluationAllowance, DeclaredValidationAllowance,
    DeclaredWorkSpec, DestroySchedule, DestroySize, DeterministicRng, Engine,
    FeasibilityFirstScore, IterationBudget, LnsProposer, MinConflictsRepair, NoQuality,
    NoopRecorder, Observers, PhaseWorkBudget, PhaseWorkBudgetComponents, Problem as _, RandomK,
    Repair, ReproducibleRng as _, RunSequence, StoppingRule, ViolationCount,
};

use super::{
    CandidateWorkloadDescriptor, LnsSelector, LnsWorkload, LnsWorkloadDescriptor,
    RegisteredWorkload, WorkloadError, WorkloadResult,
};

mod terminal;

use terminal::{byte_terminal, schedule_terminal};

const GRAPH_ORDER: usize = 32;
const GRAPH_EDGE_PERCENT: u64 = 25;
const GRAPH_COLOURS: u8 = 4;
const NQUEENS_SIDE: u8 = 16;

fn employee_phase_work_budget(
    problem: &constraint_solver_lns::CspProblem<Shift, ScheduleQuality>,
    iterations: u64,
    destroy: usize,
) -> PhaseWorkBudget<DeclaredWorkSpec> {
    let decisions = u64::try_from(problem.inventory().domains.len()).unwrap_or(u64::MAX);
    let constraints =
        u64::try_from(problem.inventory().constraint_scopes.len()).unwrap_or(u64::MAX);
    let destroyed = u64::try_from(destroy).unwrap_or(u64::MAX);
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(iterations.saturating_mul(destroyed).saturating_mul(64)),
        realization: CountedWork(iterations.saturating_mul(destroyed).saturating_mul(64)),
        repair_construction: CountedWork(iterations.saturating_mul(destroyed).saturating_mul(64)),
        backend: CountedWork(iterations.saturating_mul(destroyed).saturating_mul(64)),
        materialization: CountedWork(iterations.saturating_mul(destroyed).saturating_mul(64)),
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

struct PreparedNQueens {
    descriptor: LnsWorkloadDescriptor,
    runs: Vec<(u64, Vec<u8>, DeterministicRng)>,
}

struct PreparedGraphColouring {
    descriptor: LnsWorkloadDescriptor,
    runs: Vec<(u64, GraphColouring)>,
}

struct PreparedEmployeeScheduling {
    descriptor: LnsWorkloadDescriptor,
    runs: Vec<EmployeeRun>,
}

struct EmployeeRun {
    seed: u64,
    problem: constraint_solver_lns::CspProblem<Shift, ScheduleQuality>,
    initial: Vec<Shift>,
    search_rng: DeterministicRng,
}

/// One descriptor whose fixtures and backend have been prepared outside the
/// measured solve boundary.
pub struct PreparedRegisteredWorkload {
    workload: RegisteredWorkload,
    inner: PreparedWorkload,
}

enum PreparedWorkload {
    NQueens(PreparedNQueens),
    GraphColouring(PreparedGraphColouring),
    EmployeeScheduling(PreparedEmployeeScheduling),
    Candidate {
        run: Box<crate::candidate_profile::PreparedCandidateProfileRun>,
        repetitions: u64,
    },
}

/// Prepares fixtures and backend selection before an allocator profiler starts.
pub fn prepare_registered_workload(
    workload: RegisteredWorkload,
) -> Result<PreparedRegisteredWorkload, WorkloadError> {
    let inner = match workload.clone() {
        RegisteredWorkload::Lns(descriptor) => prepare_lns(descriptor)?,
        RegisteredWorkload::Candidate(descriptor) => prepare_candidate(descriptor)?,
    };
    Ok(PreparedRegisteredWorkload { workload, inner })
}

fn prepare_lns(descriptor: LnsWorkloadDescriptor) -> Result<PreparedWorkload, WorkloadError> {
    match descriptor.problem {
        LnsWorkload::NQueensPermutation => {
            if let Some(selector) = descriptor.selector {
                return Err(WorkloadError::SelectorNotSupported {
                    problem: descriptor.problem,
                    selector,
                });
            }
            let mut runs = Vec::new();
            for seed in consecutive_seeds(descriptor) {
                let rng = DeterministicRng::new(seed);
                let mut init_rng = rng.fork("initial-board");
                let initial = random_permutation(NQUEENS_SIDE, &mut init_rng);
                runs.push((seed, initial, rng.fork("search")));
            }
            Ok(PreparedWorkload::NQueens(PreparedNQueens {
                descriptor,
                runs,
            }))
        }
        LnsWorkload::GraphColouring => {
            let mut runs = Vec::new();
            for seed in consecutive_seeds(descriptor) {
                let mut graph_rng = DeterministicRng::new(seed).fork("profile-fixture");
                let problem = GraphColouring::new(
                    instances::erdos_renyi(GRAPH_ORDER, GRAPH_EDGE_PERCENT, &mut graph_rng),
                    GRAPH_COLOURS,
                );
                runs.push((seed, problem));
            }
            Ok(PreparedWorkload::GraphColouring(PreparedGraphColouring {
                descriptor,
                runs,
            }))
        }
        LnsWorkload::EmployeeScheduling => {
            let mut runs = Vec::new();
            for seed in consecutive_seeds(descriptor) {
                let instance = two_week_instance();
                let problem = schedule_problem(&instance);
                let root = DeterministicRng::new(seed);
                let mut init_rng = root.fork("initial-assignment");
                let initial = problem.random_assignment(&mut init_rng);
                runs.push(EmployeeRun {
                    seed,
                    problem,
                    initial,
                    search_rng: root.fork("search"),
                });
            }
            Ok(PreparedWorkload::EmployeeScheduling(
                PreparedEmployeeScheduling { descriptor, runs },
            ))
        }
    }
}

fn consecutive_seeds(descriptor: LnsWorkloadDescriptor) -> impl Iterator<Item = u64> {
    (0..descriptor.seed_count.get()).map(move |offset| descriptor.seed_start.wrapping_add(offset))
}

fn prepare_candidate(
    descriptor: CandidateWorkloadDescriptor,
) -> Result<PreparedWorkload, WorkloadError> {
    let arguments = RegisteredWorkload::Candidate(descriptor.clone())
        .arguments()
        .into_iter()
        .skip(1)
        .map(std::ffi::OsString::from);
    let run = crate::candidate_profile::parse_args(arguments)
        .map_err(|error| WorkloadError::Candidate(error.to_string()))?
        .prepare()
        .map_err(|error| WorkloadError::Candidate(error.to_string()))?;
    Ok(PreparedWorkload::Candidate {
        run: Box::new(run),
        repetitions: descriptor.repetitions.get(),
    })
}

impl PreparedRegisteredWorkload {
    /// Runs only the prepared solve boundaries and returns deterministic replay
    /// evidence.
    pub fn run(self) -> Result<WorkloadResult, WorkloadError> {
        let Self { workload, inner } = self;
        let (runs, terminals) = match inner {
            PreparedWorkload::NQueens(prepared) => run_nqueens(&prepared),
            PreparedWorkload::GraphColouring(prepared) => run_graph(&prepared),
            PreparedWorkload::EmployeeScheduling(prepared) => run_employee_scheduling(prepared),
            PreparedWorkload::Candidate { run, repetitions } => {
                let summary = run
                    .run()
                    .map_err(|error| WorkloadError::Candidate(error.to_string()))?;
                (
                    repetitions,
                    vec![super::WorkloadTerminal::Candidate {
                        feasible: summary.feasible,
                        infeasible: summary.infeasible,
                    }],
                )
            }
        };
        Ok(WorkloadResult {
            workload,
            runs,
            terminals,
        })
    }
}

fn run_nqueens(prepared: &PreparedNQueens) -> (u64, Vec<super::WorkloadTerminal>) {
    let mut terminals = Vec::with_capacity(prepared.runs.len());
    let mut runs = RunSequence::new();
    for (seed, initial, search_rng) in &prepared.runs {
        let repair = RepermuteColumns::new(RandomK);
        let workspace =
            <RepermuteColumns<RandomK> as Repair<PermutationNQueens>>::new_workspace(&repair);
        let report = Engine::builder()
            .started(runs.start_run(prepared.descriptor))
            .problem(PermutationNQueens::new(NQUEENS_SIDE))
            .proposer(LnsProposer::new(repair, workspace))
            .observers(Observers::new(
                DestroySchedule::fixed(DestroySize::new(prepared.descriptor.destroy)),
                NoopRecorder,
            ))
            .initial(initial.clone())
            .budget(IterationBudget::iterations(prepared.descriptor.iterations))
            .phase_work_budget(permutation_phase_work_budget(
                NQUEENS_SIDE,
                DestroySize::new(prepared.descriptor.destroy),
                prepared.descriptor.iterations,
            ))
            .rng(search_rng.clone())
            .stopping(StoppingRule::none())
            .acceptance(AcceptancePolicy::greedy())
            .build()
            .run_to_terminal();
        terminals.push(byte_terminal(*seed, &report));
    }
    (prepared.descriptor.seed_count.get(), terminals)
}

fn run_graph(prepared: &PreparedGraphColouring) -> (u64, Vec<super::WorkloadTerminal>) {
    let mut terminals = Vec::with_capacity(prepared.runs.len());
    let mut runs = RunSequence::new();
    for (seed, problem) in &prepared.runs {
        let selector = prepared.descriptor.selector.unwrap_or(LnsSelector::RandomK);
        let repair = MinConflictsRepair::new(selector);
        let workspace =
            <MinConflictsRepair<LnsSelector> as Repair<GraphColouring>>::new_workspace(&repair);
        let report = Engine::builder()
            .started(runs.start_run(prepared.descriptor))
            .problem(problem.clone())
            .proposer(LnsProposer::new(repair, workspace))
            .observers(Observers::new(
                DestroySchedule::fixed(DestroySize::new(prepared.descriptor.destroy)),
                NoopRecorder,
            ))
            .initial(constraint_solver_example_lns_graph_coloring::monochrome_start(GRAPH_ORDER))
            .budget(IterationBudget::iterations(prepared.descriptor.iterations))
            .phase_work_budget(problem.phase_work_budget(
                prepared.descriptor.iterations.get(),
                prepared.descriptor.destroy.get(),
            ))
            .rng(DeterministicRng::new(*seed))
            .stopping(StoppingRule::none().with_target(FeasibilityFirstScore::new(
                ViolationCount::new(0),
                NoQuality,
            )))
            .acceptance(AcceptancePolicy::greedy())
            .build()
            .run_to_terminal();
        terminals.push(byte_terminal(*seed, &report));
    }
    (prepared.descriptor.seed_count.get(), terminals)
}

fn run_employee_scheduling(
    prepared: PreparedEmployeeScheduling,
) -> (u64, Vec<super::WorkloadTerminal>) {
    let PreparedEmployeeScheduling { descriptor, runs } = prepared;
    let mut terminals = Vec::with_capacity(runs.len());
    let mut run_sequence = RunSequence::new();
    let selector = descriptor.selector.unwrap_or(LnsSelector::RandomK);
    for EmployeeRun {
        seed,
        problem,
        initial,
        search_rng,
    } in runs
    {
        let repair = MinConflictsRepair::new(selector);
        let workspace = <MinConflictsRepair<LnsSelector> as Repair<
            constraint_solver_lns::CspProblem<Shift, ScheduleQuality>,
        >>::new_workspace(&repair);
        let phase_work_budget = employee_phase_work_budget(
            &problem,
            descriptor.iterations.get(),
            descriptor.destroy.get(),
        );
        let report = Engine::builder()
            .started(run_sequence.start_run(descriptor))
            .problem(problem)
            .proposer(LnsProposer::new(repair, workspace))
            .observers(Observers::new(
                DestroySchedule::fixed(DestroySize::new(descriptor.destroy)),
                NoopRecorder,
            ))
            .initial(initial)
            .budget(IterationBudget::iterations(descriptor.iterations))
            .phase_work_budget(phase_work_budget)
            .rng(search_rng)
            .stopping(StoppingRule::none())
            .acceptance(AcceptancePolicy::greedy())
            .build()
            .run_to_terminal();
        terminals.push(schedule_terminal(seed, &report));
    }
    (descriptor.seed_count.get(), terminals)
}
