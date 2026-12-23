// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shared structural fixtures for lifecycle and operator laws.

#![allow(
    clippy::definition_in_module_root,
    reason = "shared integration-test fixture roots expose one reusable helper API"
)]
#![allow(clippy::expect_used, reason = "law fixtures fail loudly")]
#![allow(dead_code, reason = "each integration suite uses a fixture subset")]
#![allow(
    clippy::redundant_pub_crate,
    clippy::option_if_let_else,
    reason = "shared private fixture modules expose different subsets per test binary"
)]
#![allow(
    unused_mut,
    reason = "shared proposer macro exposes mutable RNG context"
)]

use std::collections::VecDeque;
use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_lns::{
    AcceptancePolicy, Advance, ChangedValue, CountedPrecondition, CountedWork, CountedWorkSpec,
    CspProblem, DeclaredWorkSpec, DestroySchedule, DestroySize, DeterministicRng, Engine,
    EventRecorder, FeasibilityFirstScore, IterationBudget, IterationGrant, LifecycleEventFor,
    LnsProposer, MinConflictsRepair, NoPolicy, NoQuality, Observers, OrderedValues, PhaseFailure,
    PhaseFailureCode, PhaseWorkBudget, PhaseWorkBudgetComponents, PolicyState, ProbeMeter,
    ProposalContext, ProposalData, ProposalMenu, Propose, ReadOnlyPolicy, RecordingRecorder,
    RelationEdge, RelationEdges, Repair, RepairResult, RepairSelection, ReproducibleRng as _,
    RunSequence, SelectFreed, StoppingRule, TerminalResult, ViolationCount, advance_or_finish,
};

mod countdown;
pub(crate) use countdown::{
    Countdown, CountdownAction, CountdownCandidate, countdown_candidate_result,
    select_countdown_action,
};

fn candidate<'menu>(
    context: ProposalContext<'_, Countdown, ()>,
    menu: ProposalMenu<'menu, Countdown>,
    next: u32,
) -> ProposalData<'menu, Countdown> {
    let Some(action) = menu.actions().next() else {
        return menu.unavailable(CountedPrecondition(0)).finish_empty();
    };
    let evidence = CountdownCandidate::transition(*context.current().state(), next);
    let selected = advance_or_finish!(menu.select(action, CountedWork(1)));
    let realized_domain = OrderedValues::try_new(vec![()]).expect("one realized atom is unique");
    let requested_to_realized = RelationEdges::try_new(
        vec![RelationEdge::new((), ())],
        selected.requested(),
        &realized_domain,
    )
    .expect("unit relation is valid");
    let realized_stage = advance_or_finish!(selected.realize(
        realized_domain,
        requested_to_realized,
        CountedWork(1)
    ));
    let constructed = advance_or_finish!(realized_stage.repair_constructed(CountedWork(1)));
    let attempted = advance_or_finish!(constructed.attempt(evidence, CountedWork(1)));
    let changed = if next == *context.current().state() {
        OrderedValues::try_new(Vec::new()).expect("empty changed facts are unique")
    } else {
        OrderedValues::try_new(vec![
            ChangedValue::try_new((), *context.current().state(), next)
                .expect("candidate changes the countdown value"),
        ])
        .expect("one changed fact is unique")
    };
    let changed_to_realized = RelationEdges::try_new(
        changed
            .iter()
            .cloned()
            .map(|change| RelationEdge::new(change, ()))
            .collect(),
        &changed,
        &OrderedValues::try_new(vec![()]).expect("one realized atom is unique"),
    )
    .expect("changed countdown facts belong to realized scope");
    advance_or_finish!(attempted.materialize(next, changed, changed_to_realized, CountedWork(1)))
        .propose_empty()
}

fn exhausted(menu: ProposalMenu<'_, Countdown>) -> ProposalData<'_, Countdown> {
    menu.unavailable(CountedPrecondition(1)).finish_empty()
}

fn pass(menu: ProposalMenu<'_, Countdown>) -> ProposalData<'_, Countdown> {
    menu.failed(
        CountedWork(1),
        PhaseFailure::new(PhaseFailureCode::ProducerRejected, 0),
    )
    .finish_empty()
}

macro_rules! unit_policy_proposer {
    ($type:ty, |$this:ident, $context:ident, $menu:ident| $body:block) => {
        impl Propose<Countdown> for $type {
            type PolicyView = ();

            fn propose<'menu>(
                &mut self,
                context: ProposalContext<'_, Countdown, Self::PolicyView>,
                menu: ProposalMenu<'menu, Countdown>,
            ) -> ProposalData<'menu, Countdown> {
                let $this = self;
                let mut $context = context;
                let $menu = menu;
                $body
            }
        }
    };
}

pub(crate) struct StepDown;
unit_policy_proposer!(StepDown, |_this, context, menu| {
    if let Some(next) = context.current().state().checked_sub(1) {
        candidate(context, menu, next)
    } else {
        exhausted(menu)
    }
});

pub(crate) struct StepUp;
unit_policy_proposer!(StepUp, |_this, context, menu| {
    let next = context.current().state().saturating_add(1);
    candidate(context, menu, next)
});

pub(crate) struct RandomStep;
unit_policy_proposer!(RandomStep, |_this, context, menu| {
    let next = if context.rng().next_bool() {
        context.current().state().saturating_add(1)
    } else {
        context.current().state().saturating_sub(1)
    };
    candidate(context, menu, next)
});

pub(crate) struct PassNTimesThenExhaust {
    passes_left: u64,
}

impl PassNTimesThenExhaust {
    pub(crate) const fn new(passes: u64) -> Self {
        Self {
            passes_left: passes,
        }
    }
}

unit_policy_proposer!(PassNTimesThenExhaust, |this, _context, menu| {
    if this.passes_left == 0 {
        exhausted(menu)
    } else {
        this.passes_left -= 1;
        pass(menu)
    }
});

pub(crate) struct Script<T = u32> {
    steps: VecDeque<T>,
}

impl<T> Script<T> {
    pub(crate) fn new(steps: impl IntoIterator<Item = T>) -> Self {
        Self {
            steps: steps.into_iter().collect(),
        }
    }
}

unit_policy_proposer!(Script<u32>, |this, context, menu| {
    if let Some(next) = this.steps.pop_front() {
        candidate(context, menu, next)
    } else {
        exhausted(menu)
    }
});

pub(crate) struct ProposeCurrent;
unit_policy_proposer!(ProposeCurrent, |_this, context, menu| {
    let next = *context.current().state();
    candidate(context, menu, next)
});

pub(crate) struct ExhaustAlways;
unit_policy_proposer!(ExhaustAlways, |_this, _context, menu| { exhausted(menu) });

pub(crate) struct PassAlways;
unit_policy_proposer!(PassAlways, |_this, _context, menu| { pass(menu) });

pub(crate) struct RandomPassStep;
unit_policy_proposer!(RandomPassStep, |_this, context, menu| {
    if context.rng().next_bool() {
        pass(menu)
    } else {
        let next = context.current().state().saturating_sub(1);
        candidate(context, menu, next)
    }
});

pub(crate) struct BurnThenFailRepair;

impl Repair<Countdown> for BurnThenFailRepair {
    type Workspace = ();

    fn new_workspace(&self) -> Self::Workspace {}

    fn select<'menu>(
        &self,
        context: constraint_solver_lns::SelectionContext<'menu, '_, Countdown>,
        _workspace: &mut Self::Workspace,
    ) -> RepairSelection<'menu, Countdown>
    where
        CountdownAction: 'menu,
    {
        let constraint_solver_lns::SelectionContext {
            destroy, actions, ..
        } = context;
        select_countdown_action(destroy, actions)
    }

    fn repair(
        &self,
        context: constraint_solver_lns::RepairContext<'_, Countdown>,
        _workspace: &mut Self::Workspace,
    ) -> RepairResult<Countdown> {
        let constraint_solver_lns::RepairContext {
            current,
            destroy,
            requested,
            rng,
            ..
        } = context;
        let _burned = rng.next_bool();
        let step = u32::try_from(destroy.get()).expect("fixture destroy fits u32");
        current.state().checked_sub(step).map_or_else(
            || RepairResult::RealizationFailed {
                used: CountedWork(1),
                failure: PhaseFailure::new(PhaseFailureCode::ProducerRejected, u64::from(step)),
            },
            |next| countdown_candidate_result(requested, *current.state(), next),
        )
    }
}

pub(crate) fn destroy_size(elements: usize) -> DestroySize {
    DestroySize::new(NonZeroUsize::new(elements).expect("test destroy sizes are non-zero"))
}

pub(crate) fn lns_step_down(
    destroy_elements: usize,
) -> (LnsProposer<BurnThenFailRepair, ()>, DestroySchedule) {
    (
        LnsProposer::new(BurnThenFailRepair, ()),
        DestroySchedule::fixed(destroy_size(destroy_elements)),
    )
}

pub(crate) const fn budget(iterations: u64) -> IterationBudget {
    IterationBudget::iterations(NonZeroU64::new(iterations).expect("test budgets are non-zero"))
}

pub(crate) fn phase_work_budget(initial: u32, iterations: u64) -> PhaseWorkBudget<CountedWorkSpec> {
    let allowance = CountedWork(iterations);
    let menu_per_transaction = u64::from(initial).saturating_add(iterations).max(64);
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(iterations.saturating_mul(menu_per_transaction)),
        realization: allowance,
        repair_construction: allowance,
        backend: allowance,
        materialization: allowance,
        evaluation: allowance,
        validation: allowance,
    })
}

pub(crate) const fn grant(iterations: u64) -> IterationGrant {
    IterationGrant::iterations(NonZeroU64::new(iterations).expect("test grants are non-zero"))
}

pub(crate) trait FixtureProposer {
    type Proposer: Propose<Countdown, PolicyView = <Self::Policy as ReadOnlyPolicy>::View>;
    type Policy: PolicyState<&'static str, Countdown>;

    fn into_parts(self) -> (Self::Proposer, Self::Policy);
}

macro_rules! no_policy_fixture {
    ($type:ty) => {
        impl FixtureProposer for $type {
            type Proposer = Self;
            type Policy = NoPolicy;

            fn into_parts(self) -> (Self::Proposer, Self::Policy) {
                (self, NoPolicy)
            }
        }
    };
}

no_policy_fixture!(StepDown);
no_policy_fixture!(StepUp);
no_policy_fixture!(RandomStep);
no_policy_fixture!(PassNTimesThenExhaust);
no_policy_fixture!(Script<u32>);
no_policy_fixture!(ProposeCurrent);
no_policy_fixture!(ExhaustAlways);
no_policy_fixture!(PassAlways);
no_policy_fixture!(RandomPassStep);

impl<R> FixtureProposer for (LnsProposer<R, R::Workspace>, DestroySchedule)
where
    R: Repair<Countdown>,
{
    type Proposer = LnsProposer<R, R::Workspace>;
    type Policy = DestroySchedule;

    fn into_parts(self) -> (Self::Proposer, Self::Policy) {
        self
    }
}

pub(crate) type CountdownReport<Policy> =
    TerminalResult<&'static str, Countdown, Policy, RecordingRecorder<&'static str, Countdown>>;
pub(crate) type CountdownRecorder = RecordingRecorder<&'static str, Countdown>;
pub(crate) type CountdownEngine<Proposer, Policy> =
    Engine<&'static str, Countdown, Proposer, Policy, CountdownRecorder>;
pub(crate) type CountdownRun<Policy> = (
    Vec<LifecycleEventFor<&'static str, Countdown>>,
    CountdownReport<Policy>,
);

pub(crate) fn fixture_engine<F>(
    fixture: F,
    initial: u32,
    total_budget: u64,
    seed: u64,
) -> CountdownEngine<F::Proposer, F::Policy>
where
    F: FixtureProposer,
{
    fixture_engine_configured(
        fixture,
        initial,
        total_budget,
        seed,
        StoppingRule::none(),
        AcceptancePolicy::greedy(),
    )
}

/// Test-only equivalent of the removed public declared solve entry.
///
/// Keeping this composition in one fixture helper lets kernel laws exercise
/// the exact low-level authorities without recreating a second production
/// facade. Production callers either use their problem-specific composition
/// or the common configuration facade.
#[must_use]
#[bon::builder]
pub(crate) fn solve_declared_for_tests<Configuration, V, S, Recorder>(
    configuration: Configuration,
    problem: CspProblem<V>,
    selector: S,
    destroy: DestroySchedule,
    budget: NonZeroU64,
    phase_work_budget: PhaseWorkBudget<DeclaredWorkSpec>,
    stagnation: Option<NonZeroU64>,
    probe_meter: Option<ProbeMeter>,
    acceptance: Option<AcceptancePolicy>,
    recorder: Recorder,
    rng: &DeterministicRng,
) -> TerminalResult<Configuration, CspProblem<V>, DestroySchedule, Recorder>
where
    Configuration: Clone + Eq,
    V: Copy + Eq,
    S: SelectFreed<CspProblem<V>>,
    Recorder: EventRecorder<Configuration, CspProblem<V>>,
{
    let mut init_rng = rng.fork("initial-assignment");
    let initial = problem.random_assignment(&mut init_rng);
    let solution = FeasibilityFirstScore::new(ViolationCount::new(0), NoQuality);
    let mut stopping = StoppingRule::none().with_target(solution);
    if let Some(bound) = stagnation {
        stopping = stopping.with_stagnation(bound);
    }
    let mut repair = MinConflictsRepair::new(selector);
    if let Some(meter) = probe_meter {
        repair = repair.metered(meter);
    }
    let workspace = repair.new_workspace();
    let proposer = LnsProposer::new(repair, workspace);
    let acceptance_policy = acceptance.unwrap_or_default();
    let mut runs = RunSequence::new();
    Engine::builder()
        .started(runs.start_run(configuration))
        .problem(problem)
        .proposer(proposer)
        .observers(Observers::new(destroy, recorder))
        .initial(initial)
        .budget(IterationBudget::iterations(budget))
        .phase_work_budget(phase_work_budget)
        .rng(rng.fork("search"))
        .stopping(stopping)
        .acceptance(acceptance_policy)
        .build()
        .run_to_terminal()
}

pub(crate) fn fixture_engine_configured<F>(
    fixture: F,
    initial: u32,
    total_budget: u64,
    seed: u64,
    stopping: StoppingRule<NoQuality>,
    acceptance: AcceptancePolicy,
) -> CountdownEngine<F::Proposer, F::Policy>
where
    F: FixtureProposer,
{
    let (proposer, policy) = fixture.into_parts();
    let mut runs = RunSequence::new();
    Engine::builder()
        .started(runs.start_run("countdown fixture"))
        .problem(Countdown)
        .proposer(proposer)
        .observers(Observers::new(policy, RecordingRecorder::default()))
        .initial(initial)
        .budget(budget(total_budget))
        .phase_work_budget(phase_work_budget(initial, total_budget))
        .rng(DeterministicRng::new(seed))
        .stopping(stopping)
        .acceptance(acceptance)
        .build()
}

pub(crate) fn drive_with_grants<O, Policy>(
    mut engine: CountdownEngine<O, Policy>,
    mut installments: impl Iterator<Item = u64>,
) -> CountdownReport<Policy>
where
    O: Propose<Countdown, PolicyView = Policy::View>,
    Policy: PolicyState<&'static str, Countdown>,
{
    loop {
        let installment = installments
            .next()
            .expect("test grant schedule must cover the whole budget");
        match engine.advance(grant(installment)) {
            Advance::Terminal(report) => break report,
            Advance::Paused(paused) => {
                assert!(
                    paused.budget_remaining() > 0,
                    "a pause must preserve remaining budget"
                );
                engine = paused;
            }
        }
    }
}

pub(crate) fn run_with_grants<F>(
    fixture: F,
    initial: u32,
    total_budget: u64,
    grants: &[u64],
    seed: u64,
) -> CountdownRun<F::Policy>
where
    F: FixtureProposer,
{
    let engine = fixture_engine(fixture, initial, total_budget, seed);
    let report = drive_with_grants(engine, grants.iter().copied());
    (report.recorder().events().to_vec(), report)
}
