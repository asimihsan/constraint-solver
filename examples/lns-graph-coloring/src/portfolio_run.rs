// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Canonical heterogeneous operator-portfolio execution.

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_lns::{
    AcceptancePolicy, CountedSelectionArbitration, DestroySchedule, DestroySize, DeterministicRng,
    Engine, EventRecorder, FeasibilityFirstScore, IterationBudget, NoQuality, Observers,
    OperatorEntry, OperatorMenu, OperatorPortfolio, PhaseWorkBudget, PortfolioSelectionPolicy,
    ProposalSource, RunSequence, SearchPolicyState, StoppingRule, TerminalResult, ViolationCount,
};

use super::{ColourConfiguration, ColourRunProblem as _, GraphColouring};

/// Concrete resumable graph-colouring portfolio engine.
pub type ColourPortfolioEngine<Selector, Recorder> = Engine<
    ColourConfiguration,
    GraphColouring,
    ProposalSource<
        OperatorPortfolio<
            GraphColouring,
            DestroySchedule,
            constraint_solver_lns::NoPolicy,
            Selector,
        >,
    >,
    SearchPolicyState<DestroySchedule, constraint_solver_lns::NoPolicy>,
    Recorder,
>;

/// Immutable uniform selector over the declared multi-member portfolio.
///
/// Scheduling randomness comes only from the engine-owned
/// `portfolio-selection` child stream. Singleton portfolios bypass this
/// policy and consume no selection draw.
#[derive(Clone, Copy, Debug, Default)]
pub struct UniformPortfolioPolicy;

impl<P> PortfolioSelectionPolicy<P> for UniformPortfolioPolicy
where
    P: constraint_solver_lns::Problem,
{
    type PolicyView = ();
    type ArbitrationUsed = CountedSelectionArbitration;

    fn select<'portfolio, 'transaction>(
        &self,
        mut menu: OperatorMenu<'portfolio, 'transaction, P>,
        _policy: &Self::PolicyView,
        rng: &mut DeterministicRng,
    ) -> constraint_solver_lns::OperatorSelectionResult<
        'portfolio,
        'transaction,
        P,
        Self::ArbitrationUsed,
    > {
        use constraint_solver_lns::ReproducibleRng as _;
        let count = menu.declaration().len();
        let target = rng
            .choose_index(count)
            .expect("validated multi-member portfolio is nonempty");
        let capability = menu
            .next_capability()
            .and_then(|first| {
                if target == 0 {
                    return Some(first);
                }
                (1..=target).filter_map(|_| menu.next_capability()).last()
            })
            .expect("validated portfolio target must have a capability");
        menu.select(
            capability,
            CountedSelectionArbitration(u64::try_from(target + 1).unwrap_or(u64::MAX)),
        )
    }
}

/// Runs a validated heterogeneous operator portfolio through the real Engine.
#[must_use]
#[bon::builder]
pub fn colour_portfolio<Selector, Recorder>(
    problem: GraphColouring,
    initial: Vec<super::Colour>,
    entries: Vec<OperatorEntry<GraphColouring, DestroySize>>,
    selector: Selector,
    destroy_vertices: usize,
    iterations: u64,
    seed: u64,
    recorder: Recorder,
) -> TerminalResult<
    ColourConfiguration,
    GraphColouring,
    SearchPolicyState<DestroySchedule, constraint_solver_lns::NoPolicy>,
    Recorder,
>
where
    Selector: PortfolioSelectionPolicy<
            GraphColouring,
            PolicyView = (),
            ArbitrationUsed = CountedSelectionArbitration,
        >,
    Recorder: EventRecorder<ColourConfiguration, GraphColouring>,
{
    portfolio_engine(
        problem,
        initial,
        entries,
        selector,
        ColourConfiguration {
            destroy_vertices,
            iterations,
            seed,
        },
        recorder,
    )
    .run_to_terminal()
}

/// Builds the same canonical portfolio path while retaining pause/resume authority.
pub fn portfolio_engine<Selector, Recorder>(
    problem: GraphColouring,
    initial: Vec<super::Colour>,
    entries: Vec<OperatorEntry<GraphColouring, DestroySize>>,
    selector: Selector,
    configuration: ColourConfiguration,
    recorder: Recorder,
) -> ColourPortfolioEngine<Selector, Recorder>
where
    Selector: PortfolioSelectionPolicy<
            GraphColouring,
            PolicyView = (),
            ArbitrationUsed = CountedSelectionArbitration,
        >,
    Recorder: EventRecorder<ColourConfiguration, GraphColouring>,
{
    let ColourConfiguration {
        destroy_vertices,
        iterations,
        seed,
    } = configuration;
    let destroy = DestroySize::new(
        NonZeroUsize::new(destroy_vertices).expect("a destroy frees at least one vertex"),
    );
    let budget = IterationBudget::iterations(
        NonZeroU64::new(iterations).expect("a run needs a nonzero budget"),
    );
    let solved = FeasibilityFirstScore::new(ViolationCount::new(0), NoQuality);
    let schedule = DestroySchedule::fixed(destroy);
    let phase_work_budget: PhaseWorkBudget<
        <GraphColouring as constraint_solver_lns::Problem>::Work,
    > = problem.phase_work_budget(iterations, destroy_vertices);
    let portfolio = OperatorPortfolio::<
        GraphColouring,
        DestroySchedule,
        constraint_solver_lns::NoPolicy,
        Selector,
    >::builder()
    .entries(entries)
    .selector(selector)
    .try_build()
    .expect("operator entries must form one valid portfolio");
    Engine::builder()
        .started(RunSequence::new().start_run(configuration))
        .problem(problem)
        .proposer(ProposalSource::portfolio(portfolio))
        .observers(Observers::new(
            SearchPolicyState::new(schedule, constraint_solver_lns::NoPolicy),
            recorder,
        ))
        .initial(initial)
        .budget(budget)
        .phase_work_budget(phase_work_budget)
        .rng(DeterministicRng::new(seed))
        .stopping(StoppingRule::none().with_target(solved))
        .acceptance(AcceptancePolicy::greedy())
        .build()
}
