// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws for min-conflicts repair over the search-space contract itself:
//! which values a repair may take, and where they come from.
//!
//! The shared computed-conflict chain is in `support_chain/`; the narrow
//! fixtures here each exist to make one law falsifiable — a menu that
//! would *win* the argmin if it leaked, a menu that is always empty, a
//! conflict vocabulary wider than the state, a menu that emits every
//! entry twice. Probe accounting has its own suite
//! (`min_conflicts_probe_laws.rs`).

#![allow(
    clippy::expect_used,
    clippy::default_numeric_fallback,
    reason = "law scaffolding fails loudly, and its literals are pinned by the u8 alphabet and \
              u32 identifiers"
)]

use std::num::NonZeroUsize;
#[path = "min_conflicts_laws/selection_trace.rs"]
mod selection_trace;
mod support_chain;

use constraint_solver_lns::{
    AcceptancePolicy, CandidateFacts, CandidateValidationError, ConflictEvaluation, ConflictSet,
    ConflictedK, CountedWork, CountedWorkSpec, DestroyActionProblem, DestroySchedule, DestroySize,
    DeterministicRng, Engine, EvaluatedCandidateFacts, EvaluatedState, EvaluationContext,
    FeasibilityFirstScore, IterationBudget, LnsProposer, MinConflictsProblem, MinConflictsRepair,
    NoQuality, NoopRecorder, Observers, OrderedValues, PhaseExecution, PhaseFailure, ProbeMeter,
    Problem, RandomK, Repair, RepairResult, ReproducibleRng as _, RunSequence, RunSetupEvaluation,
    SelectFreed, StoppingRule, TerminalCause, VariableId, ViolationCount,
};
use support_chain::{
    CellChain, ChainAction, ChainCandidate, ChainInventory, ParityChain, budget, phase_budget,
};

fn destroy_size(elements: usize) -> DestroySize {
    DestroySize::new(NonZeroUsize::new(elements).expect("test destroy sizes are non-zero"))
}

fn repair_once<P, R>(
    repair: &R,
    problem: &P,
    current: &constraint_solver_lns::EvaluatedState<P>,
    destroy: DestroySize,
    rng: &mut DeterministicRng,
) -> RepairResult<P>
where
    P: Problem<ActionEvidence = ChainAction, RequestAtom = ChainAction>,
    R: Repair<P>,
{
    let mut workspace = R::new_workspace(repair);
    let requested = problem.requested_scope(&ChainAction { destroy });
    repair.repair(
        constraint_solver_lns::RepairContext {
            problem,
            current,
            destroy,
            requested: &requested,
            rng,
        },
        &mut workspace,
    )
}

macro_rules! chain_problem_boundary {
    () => {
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
            self.0.inventory()
        }

        fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
            state
        }

        fn legal_menu(&self, state: &EvaluatedState<Self>) -> Self::Menu {
            self.0.legal_menu(state)
        }

        fn requested_scope(
            &self,
            action: &Self::ActionEvidence,
        ) -> OrderedValues<Self::RequestAtom> {
            OrderedValues::singleton(*action)
        }

        fn validate_candidate_submission(
            &self,
            current: &EvaluatedState<Self>,
            facts: &CandidateFacts<Self>,
            state: &Self::State,
        ) -> Result<(), CandidateValidationError<Self>> {
            support_chain::validate_submission::<Self>(
                current,
                facts.attempted().candidate(),
                state,
            )
        }

        fn validate_evaluated_candidate(
            &self,
            _current: &EvaluatedState<Self>,
            _candidate: &EvaluatedCandidateFacts<'_, Self>,
        ) -> PhaseExecution<(), CountedWork, Self::FinalValidationError> {
            PhaseExecution::completed((), CountedWork(1))
        }
    };
}

macro_rules! chain_candidate_evidence {
    () => {
        fn candidate_evidence(
            &self,
            repaired: &[VariableId],
            state: &[Self::Value],
        ) -> Self::CandidateEvidence {
            self.0.candidate_evidence(repaired, state)
        }
    };
}

#[test]
fn menus_are_regenerated_from_the_current_state() {
    // The same variable's menu differs across states — the
    // state-dependence that static domains cannot express, and the
    // negative control against a menu that secretly ignores the state.
    let problem = CellChain::new(3, 3);
    let mut menu = Vec::new();
    problem.candidates(&[0, 0, 0], VariableId(1), &mut menu);
    assert_eq!(menu, vec![1, 2]);
    menu.clear();
    problem.candidates(&[2, 0, 0], VariableId(1), &mut menu);
    assert_eq!(menu, vec![0, 1]);
}

#[test]
fn repaired_values_come_from_the_menu_of_the_probed_state() {
    // Every value the repair assigns is a member of the menu it
    // regenerated — here, never equal to the left neighbor at probe
    // time — across many seeds.
    let problem = CellChain::new(6, 3);
    for seed in 0..64 {
        let start = vec![0, 0, 0, 0, 0, 0];
        let current = RunSetupEvaluation::evaluate(&problem, start.clone())
            .into_parts()
            .0;
        let mut rng = DeterministicRng::new(seed).fork("menu-law");
        let proposal = repair_once(
            &MinConflictsRepair::new(ConflictedK),
            &problem,
            &current,
            destroy_size(2),
            &mut rng,
        );
        let RepairResult::Candidate { materialized, .. } = proposal else {
            panic!("an all-equal chain has conflicts, so the repair must move");
        };
        let next = materialized.state;
        for (slot, value) in next.iter().enumerate() {
            if next[slot] != start[slot] {
                // Freed cells are reassigned in reservoir output order —
                // NOT ascending — so the left neighbor at probe time may
                // be either the start value or an already-reassigned one.
                // The assertion holds against the FINAL left neighbor
                // regardless: a candidate equal to it carries at least
                // one incident conflict while every 2-entry menu offers
                // a conflict-free alternative, so the argmin never picks
                // the collision.
                assert!(
                    slot == 0 || next[slot - 1] != *value,
                    "seed {seed}: slot {slot} took a value its menu excluded",
                );
            }
        }
    }
}

#[test]
fn every_reassignment_obeys_its_own_menu_even_when_leaking_would_win() {
    // On the all-ones chain an odd slot's only lawful candidate (1)
    // conflicts on both sides, while a leaked even value would be
    // conflict-free and win the argmin — so a repair that mixes menus
    // across slots produces an even value at an odd slot, and this law
    // goes red. Correct behavior: odd slots hold 1 forever.
    let problem = ParityChain::new(6);
    for seed in 0..64 {
        let start = vec![1; 6];
        let current = RunSetupEvaluation::evaluate(&problem, start).into_parts().0;
        let mut rng = DeterministicRng::new(seed).fork("parity-law");
        let proposal = repair_once(
            &MinConflictsRepair::new(ConflictedK),
            &problem,
            &current,
            destroy_size(2),
            &mut rng,
        );
        let RepairResult::Candidate { materialized, .. } = proposal else {
            panic!("an all-ones chain has conflicts, so the repair must move");
        };
        let next = materialized.state;
        for (slot, value) in next.iter().enumerate() {
            if slot.is_multiple_of(2) {
                assert!([0, 1, 2].contains(value), "even slot left its space");
            } else {
                assert_eq!(
                    *value, 1,
                    "seed {seed}: odd slot {slot} took a leaked candidate"
                );
            }
        }
    }
}

/// The chain with every menu empty: no variable can move at all —
/// the boundary the repair must survive without a draw or a panic.
struct FrozenChain(CellChain);

impl Problem for FrozenChain {
    type State = Vec<u8>;
    type Quality = NoQuality;
    type Evaluation = ConflictEvaluation<NoQuality>;
    chain_problem_boundary!();

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (Self::Evaluation, CountedWork) {
        (self.0.evaluate_state(state), CountedWork(1))
    }
}

impl MinConflictsProblem for FrozenChain {
    type Value = u8;

    fn candidates(&self, _state: &[u8], _variable: VariableId, _menu: &mut Vec<u8>) {}

    fn conflicts_incident_to(
        &self,
        state: &[u8],
        variable: VariableId,
        scope_values: &mut Vec<u8>,
    ) -> u32 {
        self.0.conflicts_incident_to(state, variable, scope_values)
    }

    chain_candidate_evidence!();
    support_chain::chain_min_conflicts_work!();
}

impl DestroyActionProblem for FrozenChain {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        action.destroy
    }
}

#[test]
fn an_empty_menu_keeps_the_value_and_spends_nothing() {
    // Every menu is empty: the repair still returns a candidate (a
    // legal no-op), the state is unchanged, no tie-break draw is taken,
    // and no probe is charged.
    let problem = FrozenChain(CellChain::new(3, 1));
    let start = vec![0, 0, 0];
    let current = RunSetupEvaluation::evaluate(&problem, start.clone())
        .into_parts()
        .0;
    let meter = ProbeMeter::new();
    let mut rng = DeterministicRng::new(5).fork("empty-menu-law");
    let repair = MinConflictsRepair::new(ConflictedK).metered(meter.clone());
    let proposal = repair_once(&repair, &problem, &current, destroy_size(2), &mut rng);
    assert!(matches!(
        proposal,
        RepairResult::Candidate { materialized, .. } if materialized.state == start
    ));
    assert_eq!(meter.probes(), 0);
}

#[test]
fn the_conflict_source_fixture_solves_through_the_engine() {
    // End to end without any declared constraint: the computed-conflict
    // fixture reaches a conflict-free chain through the ordinary engine
    // composition, proving the trait entry needs nothing from the
    // declared layer.
    let problem = CellChain::new(8, 3);
    let solution = FeasibilityFirstScore::new(ViolationCount::new(0), NoQuality);
    let repair = MinConflictsRepair::new(ConflictedK);
    let workspace = <MinConflictsRepair<ConflictedK> as Repair<CellChain>>::new_workspace(&repair);
    let proposer = LnsProposer::new(repair, workspace);
    let mut runs = RunSequence::new();
    let report = Engine::builder()
        .started(runs.start_run("computed conflict source law"))
        .problem(problem)
        .proposer(proposer)
        .observers(Observers::new(
            DestroySchedule::fixed(DestroySize::new(
                NonZeroUsize::new(2).expect("non-zero destroy"),
            )),
            NoopRecorder,
        ))
        .initial(vec![0; 8])
        .budget(IterationBudget::iterations(budget(500)))
        .phase_work_budget(phase_budget(500))
        .rng(DeterministicRng::new(9).fork("conflict-source-law"))
        .stopping(StoppingRule::none().with_target(solution))
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal();
    assert!(matches!(report.cause, TerminalCause::TargetReached { .. }));
    assert!(report.best.evaluation().conflicts().is_empty());
}

/// The chain with its evaluation vocabulary widened past the state — the
/// carried conflict set claims more variables than the state has slots.
struct WideVocabulary(CellChain);

impl Problem for WideVocabulary {
    type State = Vec<u8>;
    type Quality = NoQuality;
    type Evaluation = ConflictEvaluation<NoQuality>;
    chain_problem_boundary!();

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (Self::Evaluation, CountedWork) {
        let narrow = self.0.evaluate_state(state);
        let conflicts = narrow.conflicts().conflicts().to_vec();
        (
            ConflictEvaluation::new(ConflictSet::new(self.0.cells() + 5, conflicts), NoQuality),
            CountedWork(1),
        )
    }
}

impl MinConflictsProblem for WideVocabulary {
    type Value = u8;

    fn candidates(&self, state: &[u8], variable: VariableId, menu: &mut Vec<u8>) {
        self.0.candidates(state, variable, menu);
    }

    fn conflicts_incident_to(
        &self,
        state: &[u8],
        variable: VariableId,
        scope_values: &mut Vec<u8>,
    ) -> u32 {
        self.0.conflicts_incident_to(state, variable, scope_values)
    }

    chain_candidate_evidence!();
    support_chain::chain_min_conflicts_work!();
}

impl DestroyActionProblem for WideVocabulary {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        action.destroy
    }
}

#[test]
fn a_wider_conflict_vocabulary_cannot_escape_the_legal_domain() {
    // The carried conflict vocabulary may be wider than this state's legal
    // variable domain. Conflicted-k intersects its pool with that exact
    // state-bound domain before repair, so the extra vocabulary cannot create
    // an out-of-range decision or be silently treated as a repairable slot.
    let problem = WideVocabulary(CellChain::new(3, 2));
    let current = RunSetupEvaluation::evaluate(&problem, vec![0, 0, 0])
        .into_parts()
        .0;
    let mut rng = DeterministicRng::new(8).fork("vocabulary-law");
    let result = repair_once(
        &MinConflictsRepair::new(ConflictedK),
        &problem,
        &current,
        destroy_size(1),
        &mut rng,
    );
    let RepairResult::Candidate { attempted, .. } = result else {
        panic!("the all-equal legal prefix supplies a conflicted variable");
    };
    assert!(
        attempted
            .evidence
            .assignments
            .iter()
            .all(|(variable, _)| variable.0 < 3),
        "repair decisions remain inside the exact state-bound legal domain",
    );
}

/// The chain with every menu entry emitted twice — a careless direct
/// implementor's menu.
struct EchoChain(CellChain);

impl Problem for EchoChain {
    type State = Vec<u8>;
    type Quality = NoQuality;
    type Evaluation = ConflictEvaluation<NoQuality>;
    chain_problem_boundary!();

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (Self::Evaluation, CountedWork) {
        (self.0.evaluate_state(state), CountedWork(1))
    }
}

impl MinConflictsProblem for EchoChain {
    type Value = u8;

    fn candidates(&self, state: &[u8], variable: VariableId, menu: &mut Vec<u8>) {
        self.0.candidates(state, variable, menu);
        let first_copy = menu.clone();
        menu.extend(first_copy);
    }

    fn conflicts_incident_to(
        &self,
        state: &[u8],
        variable: VariableId,
        scope_values: &mut Vec<u8>,
    ) -> u32 {
        self.0.conflicts_incident_to(state, variable, scope_values)
    }

    chain_candidate_evidence!();
    support_chain::chain_min_conflicts_work!();
}

impl DestroyActionProblem for EchoChain {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        action.destroy
    }
}

#[test]
fn duplicate_menu_entries_are_probed_once_and_do_not_bias_the_draw() {
    // Menus behave as ordered sets: the echoing implementor and the
    // clean one produce the SAME proposal from the same seed (no
    // double-weighted tie-breaks, no extra draws) and charge the same
    // probes. The law is exact equivalence, not a statistical claim.
    for seed in 0..32 {
        let start = vec![0, 0, 0, 0];
        let run = |echo: bool| {
            let meter = ProbeMeter::new();
            let repair = MinConflictsRepair::new(ConflictedK).metered(meter.clone());
            let mut rng = DeterministicRng::new(seed).fork("duplicate-law");
            let state = if echo {
                let problem = EchoChain(CellChain::new(4, 3));
                let current = RunSetupEvaluation::evaluate(&problem, start.clone())
                    .into_parts()
                    .0;
                let RepairResult::Candidate { materialized, .. } =
                    repair_once(&repair, &problem, &current, destroy_size(2), &mut rng)
                else {
                    panic!("conflicted chain must produce a candidate");
                };
                materialized.state
            } else {
                let problem = CellChain::new(4, 3);
                let current = RunSetupEvaluation::evaluate(&problem, start.clone())
                    .into_parts()
                    .0;
                let RepairResult::Candidate { materialized, .. } =
                    repair_once(&repair, &problem, &current, destroy_size(2), &mut rng)
                else {
                    panic!("conflicted chain must produce a candidate");
                };
                materialized.state
            };
            (state, meter.probes())
        };
        assert_eq!(run(true), run(false), "seed {seed}: echoed menus diverged");
    }
}
