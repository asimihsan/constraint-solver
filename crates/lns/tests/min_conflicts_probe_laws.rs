// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of probe accounting for min-conflicts repair.
//!
//! One probe is one candidate evaluated. The conservation laws are stated
//! twice over, deliberately: against a formula derivable from the run's
//! shape, and against a recount by a fixture that counts every menu entry
//! it serves. A meter that drifted from either would have to drift from
//! both in the same direction to survive.
//!
//! The shared computed-conflict chain is in `support_chain/`; the repair
//! contract's own laws are in `min_conflicts_laws.rs`.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]
#![allow(
    clippy::default_numeric_fallback,
    reason = "every literal's type is pinned by the u8 alphabet and u32 id \
              parameters; per-literal suffixes would only add noise to the \
              known-answer chains"
)]

mod support;
mod support_chain;

use constraint_solver_lns::{
    AcceptancePolicy, CandidateFacts, CandidateValidationError, ConflictEvaluation, ConflictedK,
    CountedWork, CountedWorkSpec, DeclaredEvaluationAllowance, DeclaredValidationAllowance,
    DeclaredWorkSpec, DestroyActionProblem, DestroySchedule, DeterministicRng,
    EvaluatedCandidateFacts, EvaluatedState, EvaluationContext, MinConflictsProblem,
    MinConflictsRepair, NoQuality, NoopRecorder, Observers, OrderedValues, PhaseExecution,
    PhaseFailure, PhaseWorkBudget, PhaseWorkBudgetComponents, ProbeMeter, Problem, RandomK,
    ReproducibleRng as _, RunSequence, StoppingRule, TerminalCause, VariableId,
};
use support::solve_declared_for_tests;
use support_chain::{CellChain, ChainAction, ChainCandidate, ChainInventory, ParityChain, budget};

fn destroy_size(elements: usize) -> constraint_solver_lns::DestroySize {
    constraint_solver_lns::DestroySize::new(
        std::num::NonZeroUsize::new(elements).expect("test destroy sizes are non-zero"),
    )
}

fn chain_phase_budget(iterations: u64) -> PhaseWorkBudget<CountedWorkSpec> {
    let allowance = CountedWork(iterations.saturating_mul(64));
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: allowance,
        realization: allowance,
        repair_construction: allowance,
        backend: allowance,
        materialization: allowance,
        evaluation: allowance,
        validation: allowance,
    })
}

fn declared_probe_phase_budget(iterations: u64) -> PhaseWorkBudget<DeclaredWorkSpec> {
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(iterations.saturating_mul(16)),
        realization: CountedWork(iterations.saturating_mul(16)),
        repair_construction: CountedWork(iterations.saturating_mul(16)),
        backend: CountedWork(iterations.saturating_mul(16)),
        materialization: CountedWork(iterations.saturating_mul(16)),
        evaluation: DeclaredEvaluationAllowance {
            evaluations: iterations,
            constraint_tests: iterations,
            soft_objective_evaluations: iterations,
        },
        validation: DeclaredValidationAllowance {
            validations: iterations,
            decisions: iterations.saturating_mul(4),
            constraint_tests: iterations,
            soft_objective_evaluations: iterations,
            evaluation_comparisons: iterations,
        },
    })
}

#[test]
fn probes_are_conserved_against_the_derivable_formula() {
    // The conservation law of candidate-probe work: under random-k
    // destroys on a declared problem, every charged iteration reassigns
    // exactly min(k, variables) cells, each probing its whole static
    // domain — so the meter must equal iterations x k x |domain|, with
    // no probe invented or lost. The fixture is unsatisfiable so the
    // run spends its whole budget and the formula covers every
    // iteration.
    let mut problem = constraint_solver_lns::CspProblem::new();
    let ids = problem.variables(4, vec![0_u8, 1, 2]);
    problem.constraint(vec![ids[0]], |_scope| false);

    let meter = ProbeMeter::new();
    let phase_work_budget = declared_probe_phase_budget(40);
    let report = solve_declared_for_tests()
        .configuration("probe conservation formula")
        .problem(problem)
        .selector(RandomK)
        .destroy(DestroySchedule::fixed(destroy_size(2)))
        .budget(budget(40))
        .phase_work_budget(phase_work_budget)
        .maybe_stagnation(None)
        .maybe_probe_meter(Some(meter.clone()))
        .maybe_acceptance(None)
        .recorder(constraint_solver_lns::NoopRecorder)
        .rng(&DeterministicRng::new(3))
        .call();
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 40);
    assert_eq!(meter.probes(), 40 * 2 * 3);
}

#[test]
fn probes_and_evaluation_agree_on_incidence() {
    // The consistency law the trait states: the counting probe must
    // equal the incidence the evaluation derives, or ranking (probes)
    // and acceptance (scores) silently disagree. Checked for every
    // variable over many random states of both chain fixtures.
    let chain = CellChain::new(6, 3);
    let parity = ParityChain::new(6);
    let mut rng = DeterministicRng::new(21).fork("agreement-law");
    let mut scratch = Vec::new();
    for _draw in 0..64 {
        let state: Vec<u8> = std::iter::repeat_with(|| {
            u8::try_from(rng.choose_index(3).expect("non-empty range")).expect("fits u8")
        })
        .take(6)
        .collect();
        for id in 0..6 {
            let variable = VariableId(id);
            assert_eq!(
                chain.conflicts_incident_to(&state, variable, &mut scratch),
                chain.evaluate_state(&state).conflicts().incidence(variable),
                "chain probe/evaluation divergence at {state:?} variable {id}",
            );
            assert_eq!(
                parity.conflicts_incident_to(&state, variable, &mut scratch),
                parity
                    .evaluate_with_work(&state, EvaluationContext::RunSetup)
                    .0
                    .conflicts()
                    .incidence(variable),
                "parity probe/evaluation divergence at {state:?} variable {id}",
            );
        }
    }
}

/// The chain counting every menu entry it serves — the independent
/// recount for probe conservation under regenerated menus.
struct CountingChain {
    inner: CellChain,
    served: std::rc::Rc<std::cell::Cell<u64>>,
}

impl Problem for CountingChain {
    type State = Vec<u8>;
    type Quality = NoQuality;
    type Evaluation = ConflictEvaluation<NoQuality>;
    type Inventory = ChainInventory;
    type StateKey = Vec<u8>;
    type Menu = Vec<ChainAction>;
    type ActionEvidence = ChainAction;
    type CandidateEvidence = ChainCandidate;
    type RequestAtom = ChainAction;
    type RealizedAtom = VariableId;
    type DecisionAtom = VariableId;
    type DecisionValue = u8;
    type RealizationValidationError = PhaseFailure;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        self.inner.inventory()
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, state: &EvaluatedState<Self>) -> Self::Menu {
        self.inner.legal_menu(state)
    }

    fn requested_scope(&self, action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(*action)
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (Self::Evaluation, CountedWork) {
        (self.inner.evaluate_state(state), CountedWork(1))
    }

    fn validate_candidate_submission(
        &self,
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        support_chain::validate_submission::<Self>(current, facts.attempted().candidate(), state)
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        _candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), CountedWork, Self::FinalValidationError> {
        PhaseExecution::completed((), CountedWork(1))
    }
}

impl DestroyActionProblem for CountingChain {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> constraint_solver_lns::DestroySize {
        action.destroy
    }
}

impl MinConflictsProblem for CountingChain {
    type Value = u8;

    fn candidates(&self, state: &[u8], variable: VariableId, menu: &mut Vec<u8>) {
        let before = menu.len();
        self.inner.candidates(state, variable, menu);
        let appended = u64::try_from(menu.len() - before).expect("menu sizes fit u64");
        self.served.set(self.served.get() + appended);
    }

    fn conflicts_incident_to(
        &self,
        state: &[u8],
        variable: VariableId,
        scope_values: &mut Vec<u8>,
    ) -> u32 {
        self.inner
            .conflicts_incident_to(state, variable, scope_values)
    }

    fn candidate_evidence(
        &self,
        repaired: &[VariableId],
        state: &[Self::Value],
    ) -> Self::CandidateEvidence {
        self.inner.candidate_evidence(repaired, state)
    }

    support_chain::chain_min_conflicts_work!();
}

#[test]
fn probes_are_conserved_through_regenerated_menus_and_conflicted_destroys() {
    // The conservation law's second face: with menus regenerated per
    // reassignment and conflicted-k destroys, the meter must equal the
    // problem's own count of menu entries served (distinct in this
    // fixture) — no probe invented, none lost, no matter which
    // variables each seed frees.
    use constraint_solver_lns::{Engine, IterationBudget, LnsProposer};
    let served = std::rc::Rc::new(std::cell::Cell::new(0));
    let problem = CountingChain {
        inner: CellChain::new(6, 3),
        served: std::rc::Rc::clone(&served),
    };
    let meter = ProbeMeter::new();
    let repair = MinConflictsRepair::new(ConflictedK).metered(meter.clone());
    let workspace = <MinConflictsRepair<ConflictedK> as constraint_solver_lns::Repair<
        CountingChain,
    >>::new_workspace(&repair);
    let proposer = LnsProposer::new(repair, workspace);
    let mut runs = RunSequence::new();
    let report = Engine::builder()
        .started(runs.start_run("regenerated menu conservation"))
        .problem(problem)
        .proposer(proposer)
        .observers(Observers::new(
            DestroySchedule::fixed(destroy_size(2)),
            NoopRecorder,
        ))
        .initial(vec![0; 6])
        .budget(IterationBudget::iterations(budget(50)))
        .phase_work_budget(chain_phase_budget(50))
        .rng(DeterministicRng::new(13).fork("regenerated-conservation-law"))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal();
    assert!(report.iterations > 0);
    assert_eq!(meter.probes(), served.get());
    assert!(meter.probes() > 0);
}

#[test]
fn a_shared_meter_accumulates_across_runs() {
    // The meter's documented cumulative contract, pinned: two runs
    // through one handle total exactly the sum of the same runs
    // metered separately.
    let solo = |seed: u64| {
        let mut problem = constraint_solver_lns::CspProblem::new();
        let ids = problem.variables(4, vec![0_u8, 1, 2]);
        problem.constraint(vec![ids[0]], |_scope| false);
        let meter = ProbeMeter::new();
        let phase_work_budget = declared_probe_phase_budget(10);
        drop(
            solve_declared_for_tests()
                .configuration("solo cumulative probe law")
                .problem(problem)
                .selector(RandomK)
                .destroy(DestroySchedule::fixed(destroy_size(2)))
                .budget(budget(10))
                .phase_work_budget(phase_work_budget)
                .maybe_stagnation(None)
                .maybe_probe_meter(Some(meter.clone()))
                .maybe_acceptance(None)
                .recorder(constraint_solver_lns::NoopRecorder)
                .rng(&DeterministicRng::new(seed))
                .call(),
        );
        meter.probes()
    };
    let shared = ProbeMeter::new();
    for seed in [1, 2] {
        let mut problem = constraint_solver_lns::CspProblem::new();
        let ids = problem.variables(4, vec![0_u8, 1, 2]);
        problem.constraint(vec![ids[0]], |_scope| false);
        let phase_work_budget = declared_probe_phase_budget(10);
        drop(
            solve_declared_for_tests()
                .configuration("shared cumulative probe law")
                .problem(problem)
                .selector(RandomK)
                .destroy(DestroySchedule::fixed(destroy_size(2)))
                .budget(budget(10))
                .phase_work_budget(phase_work_budget)
                .maybe_stagnation(None)
                .maybe_probe_meter(Some(shared.clone()))
                .maybe_acceptance(None)
                .recorder(constraint_solver_lns::NoopRecorder)
                .rng(&DeterministicRng::new(seed))
                .call(),
        );
    }
    assert_eq!(shared.probes(), solo(1) + solo(2));
}
