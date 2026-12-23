// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Frozen-inventory and explicitly owned event-retention laws.

#![allow(clippy::expect_used, reason = "law fixtures fail loudly")]

use std::cell::Cell;
use std::num::NonZeroU64;

use constraint_solver_lns::{
    AcceptancePolicy, CandidateFacts, CandidateValidationError, CandidateValidationErrorData,
    ChangedValue, CountedPrecondition, CountedWork, CountedWorkSpec, DeterministicRng, Engine,
    EvaluatedCandidateFacts, EvaluationContext, FeasibilityFirstScore, IterationBudget,
    LifecycleEvent, NoPolicy, NoQuality, NoopRecorder, Observers, OrderedValues, PhaseExecution,
    PhaseFailure, PhaseFailureCode, PhaseWorkBudget, PhaseWorkBudgetComponents, Problem,
    ProposalContext, ProposalData, ProposalMenu, Propose, RecordingRecorder, RelationEdge,
    RelationEdges, RunSequence, StoppingRule, TerminalCause, ValidationUsed, ViolationCount,
    advance_or_finish,
};

fn phase_budget(iterations: u64) -> PhaseWorkBudget<CountedWorkSpec> {
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(iterations),
        realization: CountedWork(iterations),
        repair_construction: CountedWork(iterations),
        backend: CountedWork(iterations),
        materialization: CountedWork(iterations),
        evaluation: CountedWork(iterations),
        validation: CountedWork(iterations),
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Action;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Candidate {
    from: u32,
    to: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct StableProblem {
    inventory: Vec<u32>,
}

impl Problem for StableProblem {
    type State = u32;
    type Quality = NoQuality;
    type Evaluation = FeasibilityFirstScore<NoQuality>;
    type Inventory = Vec<u32>;
    type StateKey = u32;
    type Menu = Vec<Action>;
    type ActionEvidence = Action;
    type CandidateEvidence = Candidate;
    type RequestAtom = ();
    type RealizedAtom = ();
    type DecisionAtom = ();
    type DecisionValue = u32;
    type RealizationValidationError = PhaseFailure;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &self.inventory
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, state: &constraint_solver_lns::EvaluatedState<Self>) -> Self::Menu {
        if *state.state() == 0 {
            Vec::new()
        } else {
            vec![Action]
        }
    }

    fn requested_scope(&self, _action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(())
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (
        Self::Evaluation,
        constraint_solver_lns::EvaluationUsed<Self>,
    ) {
        (
            FeasibilityFirstScore::new(ViolationCount::new(*state), NoQuality),
            CountedWork(1),
        )
    }

    fn validate_candidate_submission(
        &self,
        current: &constraint_solver_lns::EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        let candidate = facts.attempted().candidate();
        (candidate.from == *current.state() && candidate.to == *state)
            .then_some(())
            .ok_or_else(|| {
                CandidateValidationErrorData::Realization(PhaseFailure::new(
                    PhaseFailureCode::OutputRejected,
                    u64::from(*state),
                ))
            })
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &constraint_solver_lns::EvaluatedState<Self>,
        _candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), ValidationUsed<Self>, Self::FinalValidationError> {
        PhaseExecution::completed((), CountedWork(1))
    }
}

struct Step;

impl Propose<StableProblem> for Step {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, StableProblem, Self::PolicyView>,
        menu: ProposalMenu<'menu, StableProblem>,
    ) -> ProposalData<'menu, StableProblem> {
        let Some(action) = menu.actions().next() else {
            return menu.unavailable(CountedPrecondition(0)).finish_empty();
        };
        let from = *context.current().state();
        let to = from.saturating_sub(1);
        let selected = advance_or_finish!(menu.select(action, CountedWork(1)));
        let realized_values = OrderedValues::singleton(());
        let relation = RelationEdges::try_new(
            vec![RelationEdge::new((), ())],
            selected.requested(),
            &realized_values,
        )
        .expect("the unit request realizes itself");
        let realized_stage =
            advance_or_finish!(selected.realize(realized_values, relation, CountedWork(1)));
        let constructed = advance_or_finish!(realized_stage.repair_constructed(CountedWork(1)));
        let attempted =
            advance_or_finish!(constructed.attempt(Candidate { from, to }, CountedWork(1)));
        let changed_value = ChangedValue::try_new((), from, to).expect("step changes the state");
        let changed = OrderedValues::singleton(changed_value.clone());
        let changed_relation = RelationEdges::try_new(
            vec![RelationEdge::new(changed_value, ())],
            &changed,
            &OrderedValues::singleton(()),
        )
        .expect("the unit change belongs to realized scope");
        advance_or_finish!(attempted.materialize(to, changed, changed_relation, CountedWork(1)))
            .propose_empty()
    }
}

fn stable_engine<Recorder>(
    problem: StableProblem,
    recorder: Recorder,
) -> Engine<&'static str, StableProblem, Step, NoPolicy, Recorder>
where
    Recorder: constraint_solver_lns::EventRecorder<&'static str, StableProblem>,
{
    let mut runs = RunSequence::new();
    Engine::builder()
        .started(runs.start_run("stable inventory"))
        .problem(problem)
        .proposer(Step)
        .observers(Observers::new(NoPolicy, recorder))
        .initial(4)
        .budget(IterationBudget::iterations(
            NonZeroU64::new(3).expect("nonzero budget"),
        ))
        .phase_work_budget(phase_budget(3))
        .rng(DeterministicRng::new(7))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
}

#[test]
fn equal_readable_inventories_from_distinct_allocations_replay() {
    let left = StableProblem {
        inventory: vec![1, 2, 3],
    };
    let right = StableProblem {
        inventory: vec![1, 2, 3],
    };
    assert!(!std::ptr::eq(left.inventory(), right.inventory()));
    let left_result = stable_engine(left, RecordingRecorder::default()).run_to_terminal();
    let right_result = stable_engine(right, RecordingRecorder::default()).run_to_terminal();
    assert_eq!(
        left_result.recorder().events(),
        right_result.recorder().events()
    );
}

#[test]
fn no_op_recorder_is_constant_space_and_collecting_recorder_retains_once() {
    let no_op = stable_engine(
        StableProblem {
            inventory: vec![1, 2, 3],
        },
        NoopRecorder,
    )
    .run_to_terminal();
    assert_eq!(std::mem::size_of_val(no_op.recorder()), 0);
    assert_eq!(no_op.iterations, 3);

    let recorded = stable_engine(
        StableProblem {
            inventory: vec![1, 2, 3],
        },
        RecordingRecorder::default(),
    )
    .run_to_terminal();
    let events = recorded.recorder().events();
    assert_eq!(events.len(), 5, "start + three transactions + terminal");
    let Some(LifecycleEvent::Terminal(terminal)) = events.last() else {
        panic!("the collecting recorder must retain the terminal exactly once");
    };
    assert_eq!(terminal.rng, recorded.rng);
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct MutableProblem {
    inventory: Cell<u32>,
    mutate_in_menu: bool,
    mutate_in_evaluation: bool,
    mutate_in_validation: bool,
    mutate_in_state_key: bool,
}

impl Problem for MutableProblem {
    type State = u32;
    type Quality = NoQuality;
    type Evaluation = FeasibilityFirstScore<NoQuality>;
    type Inventory = Cell<u32>;
    type StateKey = u32;
    type Menu = Vec<Action>;
    type ActionEvidence = Action;
    type CandidateEvidence = Candidate;
    type RequestAtom = ();
    type RealizedAtom = ();
    type DecisionAtom = ();
    type DecisionValue = u32;
    type RealizationValidationError = PhaseFailure;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &self.inventory
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        if self.mutate_in_state_key && *state == 0 {
            self.inventory.set(6);
        }
        state
    }

    fn legal_menu(&self, _state: &constraint_solver_lns::EvaluatedState<Self>) -> Self::Menu {
        if self.mutate_in_menu {
            self.inventory.set(2);
        }
        vec![Action]
    }

    fn requested_scope(&self, _action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(())
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        context: EvaluationContext,
    ) -> (
        Self::Evaluation,
        constraint_solver_lns::EvaluationUsed<Self>,
    ) {
        if self.mutate_in_evaluation && context == EvaluationContext::Transaction {
            self.inventory.set(4);
        }
        (
            FeasibilityFirstScore::new(ViolationCount::new(*state), NoQuality),
            CountedWork(1),
        )
    }

    fn validate_candidate_submission(
        &self,
        _current: &constraint_solver_lns::EvaluatedState<Self>,
        _facts: &CandidateFacts<Self>,
        _state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        Ok(())
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &constraint_solver_lns::EvaluatedState<Self>,
        _candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), ValidationUsed<Self>, Self::FinalValidationError> {
        if self.mutate_in_validation {
            self.inventory.set(5);
        }
        PhaseExecution::completed((), CountedWork(1))
    }
}

struct MutateDuringProposal;

impl Propose<MutableProblem> for MutateDuringProposal {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, MutableProblem, Self::PolicyView>,
        menu: ProposalMenu<'menu, MutableProblem>,
    ) -> ProposalData<'menu, MutableProblem> {
        context.problem().inventory.set(3);
        menu.failed(
            CountedWork(1),
            PhaseFailure::new(PhaseFailureCode::ProducerRejected, 3),
        )
        .finish_empty()
    }
}

struct MutateCandidate;

impl Propose<MutableProblem> for MutateCandidate {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, MutableProblem, Self::PolicyView>,
        menu: ProposalMenu<'menu, MutableProblem>,
    ) -> ProposalData<'menu, MutableProblem> {
        let Some(action) = menu.actions().next() else {
            return menu.unavailable(CountedPrecondition(0)).finish_empty();
        };
        let from = *context.current().state();
        let selected = advance_or_finish!(menu.select(action, CountedWork(1)));
        let realized_values = OrderedValues::singleton(());
        let relation = RelationEdges::try_new(
            vec![RelationEdge::new((), ())],
            selected.requested(),
            &realized_values,
        )
        .expect("the unit request realizes itself");
        let realized_stage =
            advance_or_finish!(selected.realize(realized_values, relation, CountedWork(1)));
        let constructed = advance_or_finish!(realized_stage.repair_constructed(CountedWork(1)));
        let attempted = advance_or_finish!(constructed.attempt(
            Candidate {
                from,
                to: from.saturating_sub(1),
            },
            CountedWork(1),
        ));
        let to = from.saturating_sub(1);
        let changed_value = ChangedValue::try_new((), from, to).expect("step changes the state");
        let changed = OrderedValues::singleton(changed_value.clone());
        let changed_relation = RelationEdges::try_new(
            vec![RelationEdge::new(changed_value, ())],
            &changed,
            &OrderedValues::singleton(()),
        )
        .expect("the unit change belongs to realized scope");
        advance_or_finish!(attempted.materialize(to, changed, changed_relation, CountedWork(1)))
            .propose_empty()
    }
}

fn mutable_engine(
    mutate_in_menu: bool,
) -> Engine<&'static str, MutableProblem, MutateDuringProposal, NoPolicy, NoopRecorder> {
    let mut runs = RunSequence::new();
    Engine::builder()
        .started(runs.start_run("mutable inventory"))
        .problem(MutableProblem {
            inventory: Cell::new(1),
            mutate_in_menu,
            mutate_in_evaluation: false,
            mutate_in_validation: false,
            mutate_in_state_key: false,
        })
        .proposer(MutateDuringProposal)
        .observers(Observers::new(NoPolicy, NoopRecorder))
        .initial(1)
        .budget(IterationBudget::iterations(NonZeroU64::MIN))
        .phase_work_budget(phase_budget(1))
        .rng(DeterministicRng::new(1))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
}

fn mutable_hook_engine(
    mutate_in_evaluation: bool,
    mutate_in_validation: bool,
    mutate_in_state_key: bool,
) -> Engine<&'static str, MutableProblem, MutateCandidate, NoPolicy, NoopRecorder> {
    let mut runs = RunSequence::new();
    Engine::builder()
        .started(runs.start_run("mutable hook"))
        .problem(MutableProblem {
            inventory: Cell::new(1),
            mutate_in_menu: false,
            mutate_in_evaluation,
            mutate_in_validation,
            mutate_in_state_key,
        })
        .proposer(MutateCandidate)
        .observers(Observers::new(NoPolicy, NoopRecorder))
        .initial(1)
        .budget(IterationBudget::iterations(NonZeroU64::MIN))
        .phase_work_budget(phase_budget(1))
        .rng(DeterministicRng::new(1))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
}

#[test]
#[should_panic(expected = "after menu construction")]
fn interior_inventory_mutation_during_menu_construction_fails_closed() {
    let _result = mutable_engine(true).run_to_terminal();
}

#[test]
#[should_panic(expected = "after proposal construction")]
fn interior_inventory_mutation_during_proposal_fails_closed() {
    let _result = mutable_engine(false).run_to_terminal();
}

#[test]
#[should_panic(expected = "after candidate evaluation")]
fn interior_inventory_mutation_during_evaluation_fails_closed() {
    let _result = mutable_hook_engine(true, false, false).run_to_terminal();
}

#[test]
#[should_panic(expected = "after candidate validation")]
fn interior_inventory_mutation_during_validation_fails_closed() {
    let _result = mutable_hook_engine(false, true, false).run_to_terminal();
}

#[test]
#[should_panic(expected = "after candidate state key")]
fn interior_inventory_mutation_during_candidate_state_key_fails_closed() {
    let _result = mutable_hook_engine(false, false, true).run_to_terminal();
}

#[path = "inventory_retention_laws/constant.rs"]
mod constant;
