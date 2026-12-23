// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Generated and terminal-path laws for composite policy observation.
//!
//! An independent lifecycle oracle describes the expected event shape.  The
//! policy log must be that shape expanded as destroy-then-portfolio for every
//! event, including starts, pauses/resumes, and all terminal causes exercised
//! here.  The mutation controls deliberately alter only that expected
//! sequence; they are not alternate policy implementations.

#![allow(clippy::expect_used, reason = "law fixtures fail loudly")]

#[path = "search_policy_observation_laws/lifecycle.rs"]
mod lifecycle;
mod support;

use std::{cell::RefCell, rc::Rc};

use constraint_solver_lns::{
    AcceptancePolicy, Advance, CountedSelectionArbitration, CountedWork, CountedWorkSpec,
    DeterministicRng, Engine, FeasibilityFirstScore, IterationBudget, IterationGrant,
    LifecycleEvent, LifecycleEventFor, NoQuality, Observers, OperatorEntry, OperatorMenu,
    OperatorPortfolio, OrderedValues, PhaseWorkBudget, PhaseWorkBudgetComponents, PolicyState,
    PortfolioSelectionPolicy, ProposalSource, Propose, ReadOnlyPolicy, RecordingRecorder,
    RelationEdge, RelationEdges, RunSequence, SearchPolicyState, StoppingRule, TerminalCause,
    ViolationCount,
};

use support::{Countdown, grant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EventKind {
    Start,
    Transaction(u64),
    Terminal,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ObservedEvent {
    Destroy(EventKind),
    Portfolio(EventKind),
}

#[derive(Clone)]
struct TrackingPolicy {
    role: Role,
    log: Rc<RefCell<Vec<ObservedEvent>>>,
}

#[derive(Clone, Copy)]
enum Role {
    Destroy,
    Portfolio,
}

impl ReadOnlyPolicy for TrackingPolicy {
    type View = ();

    fn view(&self) -> &Self::View {
        &()
    }
}

impl PolicyState<&'static str, Countdown> for TrackingPolicy {
    fn observe(&mut self, event: &LifecycleEventFor<&'static str, Countdown>) {
        let kind = match event {
            LifecycleEvent::Start(_) => EventKind::Start,
            LifecycleEvent::Transaction(transaction) => {
                EventKind::Transaction(transaction.transaction.get())
            }
            LifecycleEvent::Terminal(_) => EventKind::Terminal,
        };
        let observed = match self.role {
            Role::Destroy => ObservedEvent::Destroy(kind),
            Role::Portfolio => ObservedEvent::Portfolio(kind),
        };
        self.log.borrow_mut().push(observed);
    }
}

#[derive(Clone, Copy)]
struct StepDownOperator;

impl Propose<Countdown> for StepDownOperator {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        context: constraint_solver_lns::ProposalContext<'_, Countdown, ()>,
        menu: constraint_solver_lns::ProposalMenu<'menu, Countdown>,
    ) -> constraint_solver_lns::ProposalData<'menu, Countdown> {
        support::StepDown.propose(context, menu)
    }
}

#[derive(Clone, Copy)]
struct PassOperator;

impl Propose<Countdown> for PassOperator {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        context: constraint_solver_lns::ProposalContext<'_, Countdown, ()>,
        menu: constraint_solver_lns::ProposalMenu<'menu, Countdown>,
    ) -> constraint_solver_lns::ProposalData<'menu, Countdown> {
        support::PassAlways.propose(context, menu)
    }
}

#[derive(Clone, Copy)]
struct InvalidOperator;

impl Propose<Countdown> for InvalidOperator {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        context: constraint_solver_lns::ProposalContext<'_, Countdown, ()>,
        menu: constraint_solver_lns::ProposalMenu<'menu, Countdown>,
    ) -> constraint_solver_lns::ProposalData<'menu, Countdown> {
        let action = menu.actions().next().expect("the fixture has an action");
        let selected =
            constraint_solver_lns::advance_or_finish!(menu.select(action, CountedWork(1)));
        let realized = OrderedValues::try_new(vec![()]).expect("the unit domain is valid");
        let request_relation = RelationEdges::try_new(
            vec![RelationEdge::new((), ())],
            selected.requested(),
            &realized,
        )
        .expect("the unit request relation is valid");
        let realized_stage = constraint_solver_lns::advance_or_finish!(selected.realize(
            realized,
            request_relation,
            CountedWork(1),
        ));
        let constructed = constraint_solver_lns::advance_or_finish!(
            realized_stage.repair_constructed(CountedWork(1))
        );
        let current = *context.current().state();
        let next = current.saturating_sub(1);
        let attempted = constraint_solver_lns::advance_or_finish!(constructed.attempt(
            support::CountdownCandidate::transition(current, next),
            CountedWork(1),
        ));
        let changed = OrderedValues::try_new(Vec::new()).expect("the empty change set is valid");
        let changed_relation = RelationEdges::try_new(
            Vec::new(),
            &changed,
            &OrderedValues::try_new(vec![()]).expect("the unit domain is valid"),
        )
        .expect("the empty changed relation is valid");
        constraint_solver_lns::advance_or_finish!(attempted.materialize(
            next,
            changed,
            changed_relation,
            CountedWork(1),
        ))
        .propose_empty()
    }
}

struct FirstSelector;

impl PortfolioSelectionPolicy<Countdown> for FirstSelector {
    type PolicyView = ();
    type ArbitrationUsed = CountedSelectionArbitration;

    fn select<'portfolio, 'transaction>(
        &self,
        mut menu: OperatorMenu<'portfolio, 'transaction, Countdown>,
        _policy: &(),
        _rng: &mut DeterministicRng,
    ) -> constraint_solver_lns::OperatorSelectionResult<
        'portfolio,
        'transaction,
        Countdown,
        Self::ArbitrationUsed,
    > {
        let capability = menu.next_capability().expect("the fixture has two members");
        menu.select(capability, CountedSelectionArbitration(1))
    }
}

type Policy = SearchPolicyState<TrackingPolicy, TrackingPolicy>;
type Portfolio = OperatorPortfolio<Countdown, TrackingPolicy, TrackingPolicy, FirstSelector>;
type Proposer = ProposalSource<Portfolio>;
type Recorder = RecordingRecorder<&'static str, Countdown>;
type TestEngine = Engine<&'static str, Countdown, Proposer, Policy, Recorder>;
type Report = constraint_solver_lns::TerminalResult<&'static str, Countdown, Policy, Recorder>;

fn phase_work_budget(selection: u64) -> PhaseWorkBudget<CountedWorkSpec> {
    let ordinary = CountedWork(100);
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(selection),
        realization: ordinary,
        repair_construction: ordinary,
        backend: ordinary,
        materialization: ordinary,
        evaluation: ordinary,
        validation: ordinary,
    })
}

fn engine<O>(
    operator: O,
    initial: u32,
    budget_iterations: u64,
    stopping: StoppingRule<NoQuality>,
    selection: u64,
) -> (TestEngine, Rc<RefCell<Vec<ObservedEvent>>>)
where
    O: Propose<Countdown, PolicyView = ()> + Copy + 'static,
{
    let log = Rc::new(RefCell::new(Vec::new()));
    let portfolio = OperatorPortfolio::builder()
        .entries(vec![
            OperatorEntry::new("first", operator),
            OperatorEntry::new("second", operator),
        ])
        .selector(FirstSelector)
        .try_build()
        .expect("the test portfolio declaration is valid");
    let policy = SearchPolicyState::new(
        TrackingPolicy {
            role: Role::Destroy,
            log: Rc::clone(&log),
        },
        TrackingPolicy {
            role: Role::Portfolio,
            log: Rc::clone(&log),
        },
    );
    let run = RunSequence::new().start_run("composite observation law");
    let iteration_budget = IterationBudget::iterations(
        std::num::NonZeroU64::new(budget_iterations).expect("the test budget is nonzero"),
    );
    let engine = Engine::builder()
        .started(run)
        .problem(Countdown)
        .proposer(ProposalSource::portfolio(portfolio))
        .observers(Observers::new(policy, Recorder::default()))
        .initial(initial)
        .budget(iteration_budget)
        .phase_work_budget(phase_work_budget(selection))
        .rng(DeterministicRng::new(17))
        .stopping(stopping)
        .acceptance(AcceptancePolicy::greedy())
        .build();
    (engine, log)
}

fn recorded_kind(event: &LifecycleEvent<&'static str, Countdown>) -> EventKind {
    match event {
        LifecycleEvent::Start(_) => EventKind::Start,
        LifecycleEvent::Transaction(transaction) => {
            EventKind::Transaction(transaction.transaction.get())
        }
        LifecycleEvent::Terminal(_) => EventKind::Terminal,
    }
}

fn lifecycle_shape(transaction_count: u64) -> Vec<EventKind> {
    std::iter::once(EventKind::Start)
        .chain((0..transaction_count).map(EventKind::Transaction))
        .chain(std::iter::once(EventKind::Terminal))
        .collect()
}

fn recorded_shape(events: &[LifecycleEvent<&'static str, Countdown>]) -> Vec<EventKind> {
    events.iter().map(recorded_kind).collect()
}

fn expanded_shape(shape: &[EventKind]) -> Vec<ObservedEvent> {
    shape
        .iter()
        .flat_map(|&kind| [ObservedEvent::Destroy(kind), ObservedEvent::Portfolio(kind)])
        .collect()
}

fn assert_observation(
    report: &Report,
    log: &Rc<RefCell<Vec<ObservedEvent>>>,
    transaction_count: u64,
) {
    let expected_lifecycle = lifecycle_shape(transaction_count);
    assert_eq!(
        recorded_shape(report.recorder().events()),
        expected_lifecycle,
        "engine lifecycle must match the independent oracle"
    );
    let expected_observation = expanded_shape(&expected_lifecycle);
    assert_eq!(
        &*log.borrow(),
        &expected_observation,
        "composite policy must observe the independent lifecycle shape in role order"
    );
}

fn finish_after_grant(mut engine: TestEngine, installment: u64) -> Report {
    loop {
        match engine.advance(grant(installment)) {
            Advance::Terminal(report) => return report,
            Advance::Paused(paused) => engine = paused,
        }
    }
}

struct ObservationExpectation {
    selection: u64,
    transaction_count: u64,
}

fn assert_case<O>(
    operator: O,
    initial: u32,
    budget: u64,
    stopping: StoppingRule<NoQuality>,
    expected: ObservationExpectation,
    terminal: impl FnOnce(&TerminalCause<Countdown>),
) where
    O: Propose<Countdown, PolicyView = ()> + Copy + 'static,
{
    let (engine, log) = engine(operator, initial, budget, stopping, expected.selection);
    let report = engine.run_to_terminal();
    assert_observation(&report, &log, expected.transaction_count);
    terminal(&report.cause);
}

#[test]
fn every_explicit_terminal_path_observes_each_event_once_in_role_order() {
    assert_case(
        StepDownOperator,
        3,
        2,
        StoppingRule::none(),
        ObservationExpectation {
            selection: 10,
            transaction_count: 2,
        },
        |cause| {
            assert!(matches!(cause, TerminalCause::BudgetExhausted));
        },
    );
    assert_case(
        StepDownOperator,
        2,
        5,
        StoppingRule::none().with_target(FeasibilityFirstScore::new(
            ViolationCount::new(1),
            NoQuality,
        )),
        ObservationExpectation {
            selection: 10,
            transaction_count: 1,
        },
        |cause| assert!(matches!(cause, TerminalCause::TargetReached { .. })),
    );
    assert_case(
        StepDownOperator,
        0,
        5,
        StoppingRule::none().with_feasibility_target(),
        ObservationExpectation {
            selection: 10,
            transaction_count: 0,
        },
        |cause| assert!(matches!(cause, TerminalCause::FeasibilityReached { .. })),
    );
    assert_case(
        PassOperator,
        3,
        5,
        StoppingRule::none()
            .with_stagnation(std::num::NonZeroU64::new(1).expect("the bound is nonzero")),
        ObservationExpectation {
            selection: 10,
            transaction_count: 1,
        },
        |cause| assert!(matches!(cause, TerminalCause::Stagnated { .. })),
    );
    assert_case(
        StepDownOperator,
        3,
        3,
        StoppingRule::none(),
        ObservationExpectation {
            selection: 0,
            transaction_count: 1,
        },
        |cause| {
            assert!(matches!(cause, TerminalCause::PhaseWorkExhausted { .. }));
        },
    );
    assert_case(
        StepDownOperator,
        3,
        3,
        StoppingRule::none(),
        ObservationExpectation {
            selection: 1,
            transaction_count: 1,
        },
        |cause| {
            assert!(matches!(
                cause,
                TerminalCause::PhaseWorkAccountingRejected { .. }
            ));
        },
    );
    assert_case(
        InvalidOperator,
        3,
        3,
        StoppingRule::none(),
        ObservationExpectation {
            selection: 10,
            transaction_count: 1,
        },
        |cause| {
            assert!(matches!(cause, TerminalCause::ContractViolation(_)));
        },
    );
}

#[test]
fn pause_resume_and_abandonment_preserve_one_observation_stream() {
    let (first_engine, log) = engine(StepDownOperator, 4, 3, StoppingRule::none(), 10);
    let Advance::Paused(paused) = first_engine.advance(IterationGrant::iterations(
        std::num::NonZeroU64::new(1).expect("the grant is nonzero"),
    )) else {
        panic!("the first grant must pause");
    };
    let report = paused.finish();
    assert!(matches!(report.cause, TerminalCause::Abandoned { .. }));
    assert_observation(&report, &log, 1);

    let (second_engine, second_log) = engine(StepDownOperator, 4, 3, StoppingRule::none(), 10);
    let second_report = finish_after_grant(second_engine, 1);
    assert_observation(&second_report, &second_log, 3);
}

#[test]
fn dropped_duplicated_and_reordered_observations_are_rejected() {
    let (engine, log) = engine(StepDownOperator, 2, 2, StoppingRule::none(), 10);
    let report = engine.run_to_terminal();
    let observed = log.borrow().clone();
    let mut dropped = observed.clone();
    dropped.remove(1);
    let mut duplicated = observed.clone();
    duplicated.insert(1, duplicated[0]);
    let mut reordered = observed.clone();
    reordered.swap(0, 1);

    assert_eq!(
        recorded_shape(report.recorder().events()),
        lifecycle_shape(2),
        "the mutation controls use the independent lifecycle oracle"
    );
    assert_eq!(observed, expanded_shape(&lifecycle_shape(2)));
    assert_ne!(observed, dropped, "dropped dispatch mutant must be visible");
    assert_ne!(
        observed, duplicated,
        "duplicate dispatch mutant must be visible"
    );
    assert_ne!(
        observed, reordered,
        "reordered dispatch mutant must be visible"
    );
}
