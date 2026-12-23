// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::expect_used,
    reason = "test fixtures fail loudly when their own exact relations are malformed"
)]

#[path = "v2_tests/terminal.rs"]
mod terminal;

use std::num::NonZeroU64;

use crate::work::{
    CountedWork, CountedWorkSpec, ExecutionDisposition, PhaseFailure, PhaseFailureCode,
    PhaseWorkBudget, PhaseWorkBudgetComponents, PhaseWorkOutcome, PhaseWorkVector,
};
use crate::{
    AcceptancePolicy, Advance, CandidateFacts, CandidateValidationError,
    CandidateValidationErrorData, ChangedValue, DeterministicRng, Engine, EvaluatedCandidateFacts,
    EvaluatedState, EvaluationContext, FeasibilityFirstScore, IterationBudget, IterationGrant,
    LifecycleEvent, NoPolicy, NoQuality, Observers, OrderedValues, PhaseExecution, Problem,
    ProposalContext, ProposalData, ProposalMenu, Propose, RecordingRecorder, RelationEdge,
    RelationEdges, RunSequence, Score, StoppingRule, TerminalCause, TransactionOutcome,
    UnavailableCause, ViolationCount, advance_or_finish,
};

#[derive(Clone, Debug, Eq, PartialEq)]
struct CounterProblem;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CounterAction {
    Decrement,
    AlsoDecrement,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CounterRequest {
    Value,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CounterCell {
    Value,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CounterCandidate {
    before: u32,
    after: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum CounterPreflightError {
    Facts,
    State,
}

impl Problem for CounterProblem {
    type State = u32;
    type Quality = NoQuality;
    type Evaluation = FeasibilityFirstScore<NoQuality>;
    type Inventory = Vec<&'static str>;
    type StateKey = u32;
    type Menu = Vec<CounterAction>;
    type ActionEvidence = CounterAction;
    type CandidateEvidence = CounterCandidate;
    type RequestAtom = CounterRequest;
    type RealizedAtom = CounterCell;
    type DecisionAtom = CounterCell;
    type DecisionValue = u32;
    type RealizationValidationError = CounterPreflightError;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        static INVENTORY: std::sync::LazyLock<Vec<&'static str>> =
            std::sync::LazyLock::new(|| vec!["counter"]);
        &INVENTORY
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, _state: &EvaluatedState<Self>) -> Self::Menu {
        vec![CounterAction::Decrement, CounterAction::AlsoDecrement]
    }

    fn requested_scope(&self, _action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(CounterRequest::Value)
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (Self::Evaluation, CountedWork) {
        (
            Score::<Self>::new(ViolationCount::new(*state), NoQuality),
            CountedWork(1),
        )
    }

    fn validate_candidate_submission(
        &self,
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        let candidate = facts.attempted().candidate();
        let relations = facts.relations();
        let change = ChangedValue::try_new(CounterCell::Value, candidate.before, candidate.after)
            .map_err(|_change_error| {
            CandidateValidationErrorData::Realization(CounterPreflightError::Facts)
        })?;
        let facts_agree = matches!(
            facts.attempted().action(),
            CounterAction::Decrement | CounterAction::AlsoDecrement
        ) && relations.requested().as_slice() == [CounterRequest::Value]
            && relations.realized().as_slice() == [CounterCell::Value]
            && relations.changed().as_slice() == [change.clone()]
            && relations.requested_to_realized().len() == 1
            && relations.requested_to_realized().as_slice()[0].left() == &CounterRequest::Value
            && relations.requested_to_realized().as_slice()[0].right() == &CounterCell::Value
            && relations.changed_to_realized().len() == 1
            && relations.changed_to_realized().as_slice()[0].left() == &change
            && relations.changed_to_realized().as_slice()[0].right() == &CounterCell::Value;
        if !facts_agree {
            return Err(CandidateValidationErrorData::Realization(
                CounterPreflightError::Facts,
            ));
        }
        if candidate.before != *current.state() || candidate.after != *state {
            return Err(CandidateValidationErrorData::Realization(
                CounterPreflightError::State,
            ));
        }
        Ok(())
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), CountedWork, PhaseFailure> {
        let used = CountedWork(1);
        if *candidate.state() == 99 {
            PhaseExecution::failed(
                used,
                PhaseFailure::new(PhaseFailureCode::OutputRejected, 99),
            )
        } else {
            PhaseExecution::completed((), used)
        }
    }
}

#[derive(Clone, Copy)]
enum Producer {
    Success,
    StopInRealization,
    InvalidPreflight,
    InvalidFinal,
    PriorUnavailable,
}

impl Propose<CounterProblem> for Producer {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, CounterProblem, Self::PolicyView>,
        menu: ProposalMenu<'menu, CounterProblem>,
    ) -> ProposalData<'menu, CounterProblem> {
        let action = menu.actions().next().expect("fixture menu has an action");
        let selected = if matches!(self, Self::PriorUnavailable) {
            let unavailable = vec![action.unavailable(UnavailableCause::Inapplicable)];
            let selected_action = menu
                .actions()
                .nth(1)
                .expect("fixture menu has a second action");
            advance_or_finish!(menu.select(selected_action, CountedWork(4)), unavailable)
        } else {
            advance_or_finish!(menu.select(action, CountedWork(1)))
        };
        if matches!(self, Self::StopInRealization) {
            return selected
                .failed(
                    CountedWork(1),
                    PhaseFailure::new(PhaseFailureCode::ProducerRejected, 7),
                )
                .finish_empty();
        }

        let requested = selected.requested();
        let realized_domain = OrderedValues::singleton(CounterCell::Value);
        let request_relation = RelationEdges::try_new(
            vec![RelationEdge::new(CounterRequest::Value, CounterCell::Value)],
            requested,
            &realized_domain,
        )
        .expect("fixture relation uses retained endpoints");
        let realized_stage =
            advance_or_finish!(selected.realize(realized_domain, request_relation, CountedWork(1)));
        let constructed = advance_or_finish!(realized_stage.repair_constructed(CountedWork(1)));

        let before = *context.current().state();
        let after = match self {
            Self::InvalidFinal => 99,
            Self::Success
            | Self::InvalidPreflight
            | Self::StopInRealization
            | Self::PriorUnavailable => before.saturating_sub(1),
        };
        let candidate = CounterCandidate { before, after };
        let attempted = advance_or_finish!(constructed.attempt(candidate, CountedWork(1)));
        let change = ChangedValue::try_new(CounterCell::Value, before, after)
            .expect("fixture candidate always changes the value");
        let changed = OrderedValues::singleton(change.clone());
        let materialized_domain = OrderedValues::singleton(CounterCell::Value);
        let changed_relation = RelationEdges::try_new(
            vec![RelationEdge::new(change, CounterCell::Value)],
            &changed,
            &materialized_domain,
        )
        .expect("fixture changed relation uses retained endpoints");
        let submitted = if matches!(self, Self::InvalidPreflight) {
            before
        } else {
            after
        };
        advance_or_finish!(attempted.materialize(
            submitted,
            changed,
            changed_relation,
            CountedWork(1)
        ))
        .propose_empty()
    }
}

type TestEngine = Engine<
    &'static str,
    CounterProblem,
    Producer,
    NoPolicy,
    RecordingRecorder<&'static str, CounterProblem>,
>;

fn phase_budget(amount: u64) -> PhaseWorkBudget<CountedWorkSpec> {
    let allowance = CountedWork(amount);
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

fn engine(producer: Producer, initial: u32, iterations: u64, work: u64) -> TestEngine {
    engine_with_budget(producer, initial, iterations, phase_budget(work))
}

fn engine_with_budget(
    producer: Producer,
    initial: u32,
    iterations: u64,
    phase_work_budget: PhaseWorkBudget<CountedWorkSpec>,
) -> TestEngine {
    Engine::builder()
        .started(RunSequence::new().start_run("direct v2 fixture"))
        .problem(CounterProblem)
        .proposer(producer)
        .observers(Observers::new(NoPolicy, RecordingRecorder::default()))
        .initial(initial)
        .budget(IterationBudget::iterations(
            NonZeroU64::new(iterations).expect("nonzero fixture"),
        ))
        .phase_work_budget(phase_work_budget)
        .rng(DeterministicRng::new(7))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
}

#[test]
fn setup_and_success_receipt_cover_all_seven_phases_exactly() {
    let paused = match engine(Producer::Success, 2, 3, 3).advance(IterationGrant::iterations(
        NonZeroU64::new(1).expect("nonzero fixture"),
    )) {
        Advance::Paused(engine) => engine,
        Advance::Terminal(_) => panic!("one transaction must leave iteration and work allowance"),
    };
    let LifecycleEvent::Start(start) = &paused.recorder().events()[0] else {
        panic!("first event is run start");
    };
    assert_eq!(start.setup_work, CountedWork(1));
    let LifecycleEvent::Transaction(transaction) = &paused.recorder().events()[1] else {
        panic!("second event is transaction");
    };
    let receipt = transaction
        .phase_work
        .as_ref()
        .expect("success has a receipt");
    assert_complete_receipt(receipt);
    let TransactionOutcome::Decided(decided) = &transaction.outcome else {
        panic!("successful materialization must produce a decision");
    };
    assert_eq!(
        decided.candidate_facts.relations().requested().as_slice(),
        [CounterRequest::Value]
    );
    assert_eq!(
        decided.evaluation,
        Score::<CounterProblem>::new(ViolationCount::new(1), NoQuality)
    );
    assert_eq!(decided.candidate_state.ordinal.get(), 1);
    assert!(std::ptr::eq(
        decided.attempted(),
        decided.candidate_facts.attempted()
    ));
    assert_eq!(transaction.remaining.selection(), &CountedWork(2));
}

fn assert_complete_receipt(receipt: &PhaseWorkVector<CountedWorkSpec>) {
    assert_eq!(
        receipt.selection().outcome(),
        &PhaseWorkOutcome::Executed {
            used: CountedWork(1),
            disposition: ExecutionDisposition::Completed,
        }
    );
    assert_eq!(
        receipt.realization().outcome(),
        receipt.selection().outcome()
    );
    assert_eq!(
        receipt.repair_construction().outcome(),
        receipt.selection().outcome()
    );
    assert_eq!(receipt.backend().outcome(), receipt.selection().outcome());
    assert_eq!(
        receipt.materialization().outcome(),
        receipt.selection().outcome()
    );
    assert_eq!(
        receipt.evaluation().outcome(),
        receipt.selection().outcome()
    );
    assert_eq!(
        receipt.validation().outcome(),
        receipt.selection().outcome()
    );
    for allowance in [
        receipt.selection().allowance(),
        receipt.realization().allowance(),
        receipt.repair_construction().allowance(),
        receipt.backend().allowance(),
        receipt.materialization().allowance(),
        receipt.evaluation().allowance(),
        receipt.validation().allowance(),
    ] {
        assert_eq!(allowance, &CountedWork(3));
    }
}

#[test]
fn two_transactions_conserve_every_remaining_allowance() {
    let result = engine(Producer::Success, 2, 3, 2).run_to_terminal();
    assert!(matches!(
        result.cause,
        TerminalCause::PhaseWorkExhausted {
            budget_remaining: 1
        }
    ));
    assert_eq!(result.iterations, 2);
    for remaining in [
        result.phase_work_remaining.selection(),
        result.phase_work_remaining.realization(),
        result.phase_work_remaining.repair_construction(),
        result.phase_work_remaining.backend(),
        result.phase_work_remaining.materialization(),
        result.phase_work_remaining.evaluation(),
        result.phase_work_remaining.validation(),
    ] {
        assert_eq!(remaining, &CountedWork(0));
    }
}

#[test]
fn stopped_realization_carries_exact_prior_and_suffix_allowances() {
    let paused = match engine(Producer::StopInRealization, 2, 3, 3).advance(
        IterationGrant::iterations(NonZeroU64::new(1).expect("nonzero fixture")),
    ) {
        Advance::Paused(engine) => engine,
        Advance::Terminal(_) => panic!("one charged failure leaves two iterations"),
    };
    assert_eq!(paused.iterations(), 1);
    let LifecycleEvent::Transaction(transaction) = &paused.recorder().events()[1] else {
        panic!("stopped realization emits a transaction");
    };
    let TransactionOutcome::Passed(passed) = &transaction.outcome else {
        panic!("stopped realization must produce a charged pass")
    };
    assert!(matches!(
        passed,
        crate::event::PassedTransaction::PreMaterialization(_)
    ));
    assert!(passed.final_validation_failure().is_none());
    assert_eq!(transaction.remaining.selection(), &CountedWork(2));
    assert_eq!(transaction.remaining.realization(), &CountedWork(2));
    for remaining in [
        transaction.remaining.repair_construction(),
        transaction.remaining.backend(),
        transaction.remaining.materialization(),
        transaction.remaining.evaluation(),
        transaction.remaining.validation(),
    ] {
        assert_eq!(remaining, &CountedWork(3));
    }
}

#[test]
fn preflight_rejection_is_uncharged_and_never_evaluated() {
    let result = engine(Producer::InvalidPreflight, 2, 3, 3).run_to_terminal();
    assert!(matches!(result.cause, TerminalCause::ContractViolation(_)));
    assert_eq!(result.iterations, 0);
    let LifecycleEvent::Transaction(transaction) = &result.recorder().events()[1] else {
        panic!("transaction event")
    };
    assert!(transaction.phase_work.is_none());
    let Some(crate::proposal::ProposalTerminalFacts::Stopped { progress, .. }) =
        transaction.terminal.as_ref()
    else {
        panic!("preflight protocol rejection retains terminal facts")
    };
    let crate::proposal::ProposalProgressFacts::Materialized { state_ordinal, .. } = progress
    else {
        panic!("preflight rejection follows materialization")
    };
    assert_eq!(state_ordinal.get(), 1);
    assert_eq!(transaction.remaining.evaluation(), &CountedWork(3));
    assert_eq!(transaction.remaining.validation(), &CountedWork(3));
}

#[test]
fn final_validation_failure_is_charged_without_acceptance() {
    let result = engine(Producer::InvalidFinal, 2, 1, 1).run_to_terminal();
    assert!(matches!(result.cause, TerminalCause::BudgetExhausted));
    assert_eq!(result.iterations, 1);
    assert_eq!(*result.current.state(), 2);
    let LifecycleEvent::Transaction(transaction) = &result.recorder().events()[1] else {
        panic!("transaction event")
    };
    let TransactionOutcome::Passed(passed) = &transaction.outcome else {
        panic!("final validation failure must be a charged pass");
    };
    assert!(matches!(
        passed,
        crate::event::PassedTransaction::Materialized(_)
    ));
    assert!(passed.attempted().is_none());
    let failure = passed
        .final_validation_failure()
        .expect("final validation failure retains candidate evidence");
    assert_eq!(failure.candidate_state.ordinal.get(), 1);
    assert_eq!(
        failure.candidate_facts.relations().requested().as_slice(),
        [CounterRequest::Value]
    );
    assert_eq!(
        failure.evaluation,
        Score::<CounterProblem>::new(ViolationCount::new(99), NoQuality)
    );
    assert_eq!(
        failure.error,
        PhaseFailure::new(PhaseFailureCode::OutputRejected, 99)
    );
    let receipt = transaction
        .phase_work
        .as_ref()
        .expect("failed validation keeps receipt");
    assert_eq!(
        receipt.validation().outcome(),
        &PhaseWorkOutcome::Executed {
            used: CountedWork(1),
            disposition: ExecutionDisposition::Failed(PhaseFailure::new(
                PhaseFailureCode::OutputRejected,
                99
            )),
        }
    );
}
