// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Explicit employee-scheduling portfolio walkthrough.
//!
//! This companion binary deliberately uses the low-level `Engine` builder so
//! the portfolio authorities remain visible: declaration, selector policy,
//! named RNG stream, selected-operator evidence, and composed selection work.

#![allow(clippy::expect_used, reason = "walkthrough configuration fails loudly")]

use std::error::Error;
use std::io::{self, Write as _};
use std::num::NonZeroU64;

use constraint_solver_example_lns_employee_scheduling::{
    ScheduleProblem, ScheduleProposer, ScheduleSelectionArbitrationUsed, phase_work_budget,
    two_week_instance,
};
use constraint_solver_lns::{
    AcceptancePolicy, DeterministicRng, Engine, IterationBudget, NoPolicy, Observers,
    OperatorEntry, OperatorMenu, OperatorPortfolio, PortfolioSelectionPolicy, ProposalSource,
    RecordingRecorder, ReproducibleRng as _, RunSequence, SearchPolicyState, StoppingRule,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct WalkthroughConfiguration {
    seed: u64,
    iterations: NonZeroU64,
}

#[derive(Clone, Copy, Debug)]
struct FirstSelector;

impl PortfolioSelectionPolicy<ScheduleProblem> for FirstSelector {
    type PolicyView = ();
    type ArbitrationUsed = ScheduleSelectionArbitrationUsed;

    fn select<'portfolio, 'transaction>(
        &self,
        mut menu: OperatorMenu<'portfolio, 'transaction, ScheduleProblem>,
        _policy: &(),
        _rng: &mut DeterministicRng,
    ) -> constraint_solver_lns::OperatorSelectionResult<
        'portfolio,
        'transaction,
        ScheduleProblem,
        Self::ArbitrationUsed,
    > {
        let first = menu
            .next_capability()
            .expect("the declared menu is nonempty");
        menu.select(first, ScheduleSelectionArbitrationUsed { units: 1 })
    }
}

#[derive(Clone, Copy, Debug)]
struct SecondSelector;

impl PortfolioSelectionPolicy<ScheduleProblem> for SecondSelector {
    type PolicyView = ();
    type ArbitrationUsed = ScheduleSelectionArbitrationUsed;

    fn select<'portfolio, 'transaction>(
        &self,
        mut menu: OperatorMenu<'portfolio, 'transaction, ScheduleProblem>,
        _policy: &(),
        _rng: &mut DeterministicRng,
    ) -> constraint_solver_lns::OperatorSelectionResult<
        'portfolio,
        'transaction,
        ScheduleProblem,
        Self::ArbitrationUsed,
    > {
        let _first = menu.next_capability().expect("the first member exists");
        let second = menu.next_capability().expect("the second member exists");
        menu.select(second, ScheduleSelectionArbitrationUsed { units: 2 })
    }
}

type Policy = SearchPolicyState<NoPolicy, NoPolicy>;
type Recorder = RecordingRecorder<WalkthroughConfiguration, ScheduleProblem>;
type DirectEngine = Engine<
    WalkthroughConfiguration,
    ScheduleProblem,
    ProposalSource<constraint_solver_lns::DirectProposalSource<ScheduleProposer>>,
    NoPolicy,
    Recorder,
>;
type PortfolioEngine<Selector> = Engine<
    WalkthroughConfiguration,
    ScheduleProblem,
    ProposalSource<OperatorPortfolio<ScheduleProblem, NoPolicy, NoPolicy, Selector>>,
    Policy,
    Recorder,
>;

fn write_line(arguments: std::fmt::Arguments<'_>) -> io::Result<()> {
    writeln!(io::stdout(), "{arguments}")
}

fn terminal_name(cause: &constraint_solver_lns::TerminalCause<ScheduleProblem>) -> &'static str {
    match cause {
        constraint_solver_lns::TerminalCause::BudgetExhausted => "budget exhausted",
        constraint_solver_lns::TerminalCause::PhaseWorkExhausted { .. } => "phase work exhausted",
        constraint_solver_lns::TerminalCause::PhaseWorkAccountingRejected { .. } => {
            "phase accounting rejected"
        }
        constraint_solver_lns::TerminalCause::ContractViolation(_) => "contract violation",
        constraint_solver_lns::TerminalCause::Abandoned { .. } => "abandoned",
        constraint_solver_lns::TerminalCause::FeasibilityReached { .. } => "feasibility reached",
        constraint_solver_lns::TerminalCause::TargetReached { .. } => "target reached",
        constraint_solver_lns::TerminalCause::Stagnated { .. } => "stagnated",
    }
}

fn direct_engine(configuration: WalkthroughConfiguration) -> DirectEngine {
    let problem = ScheduleProblem::new(two_week_instance());
    let root = DeterministicRng::new(configuration.seed);
    let mut initial_rng = root.fork("initial-assignment");
    let initial = problem.random_assignment(&mut initial_rng);
    let work = phase_work_budget(&problem, configuration.iterations.get());
    Engine::builder()
        .started(RunSequence::new().start_run(configuration))
        .problem(problem)
        .proposer(ProposalSource::direct(
            constraint_solver_lns::DirectProposalSource::new(ScheduleProposer),
        ))
        .observers(Observers::new(NoPolicy, Recorder::default()))
        .initial(initial)
        .budget(IterationBudget::iterations(configuration.iterations))
        .phase_work_budget(work)
        .rng(root.fork("search"))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
}

fn portfolio_engine<Selector>(
    configuration: WalkthroughConfiguration,
    selector: Selector,
    singleton: bool,
) -> PortfolioEngine<Selector>
where
    Selector: PortfolioSelectionPolicy<
            ScheduleProblem,
            PolicyView = (),
            ArbitrationUsed = ScheduleSelectionArbitrationUsed,
        >,
{
    let problem = ScheduleProblem::new(two_week_instance());
    let root = DeterministicRng::new(configuration.seed);
    let mut initial_rng = root.fork("initial-assignment");
    let initial = problem.random_assignment(&mut initial_rng);
    let work = phase_work_budget(&problem, configuration.iterations.get());
    let mut entries = vec![OperatorEntry::new("single-cell", ScheduleProposer)];
    if !singleton {
        entries.push(OperatorEntry::new("dependency-expanded", ScheduleProposer));
    }
    let portfolio = OperatorPortfolio::builder()
        .entries(entries)
        .selector(selector)
        .try_build()
        .expect("the scheduling portfolio declaration is valid");
    Engine::builder()
        .started(RunSequence::new().start_run(configuration))
        .problem(problem)
        .proposer(ProposalSource::portfolio(portfolio))
        .observers(Observers::new(
            SearchPolicyState::new(NoPolicy, NoPolicy),
            Recorder::default(),
        ))
        .initial(initial)
        .budget(IterationBudget::iterations(configuration.iterations))
        .phase_work_budget(work)
        .rng(root.fork("search"))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
}

fn report_selected(
    label: &str,
    report: &constraint_solver_lns::TerminalResult<
        WalkthroughConfiguration,
        ScheduleProblem,
        Policy,
        Recorder,
    >,
) -> io::Result<()> {
    let selected: Vec<_> = report
        .recorder()
        .events()
        .iter()
        .filter_map(|event| match event {
            constraint_solver_lns::LifecycleEvent::Transaction(transaction) => {
                transaction.selected_operator.as_ref()
            }
            constraint_solver_lns::LifecycleEvent::Start(_)
            | constraint_solver_lns::LifecycleEvent::Terminal(_) => None,
        })
        .map(|operator| operator.operator().as_str())
        .collect();
    let selected_names = selected.join(", ");
    write_line(format_args!(
        "{label}: iterations={}, terminal={}, selected=[{selected_names}]",
        report.iterations,
        terminal_name(&report.cause)
    ))?;
    if let Some(operator) = report
        .recorder()
        .events()
        .iter()
        .find_map(|event| match event {
            constraint_solver_lns::LifecycleEvent::Transaction(transaction) => {
                transaction.selected_operator.as_ref()
            }
            constraint_solver_lns::LifecycleEvent::Start(_)
            | constraint_solver_lns::LifecycleEvent::Terminal(_) => None,
        })
    {
        write_line(format_args!(
            "  first selected operator={} ordinal={}",
            operator.operator(),
            operator.ordinal().get(),
        ))?;
    }
    if let Some(transaction) = report
        .recorder()
        .events()
        .iter()
        .find_map(|event| match event {
            constraint_solver_lns::LifecycleEvent::Transaction(transaction) => Some(transaction),
            constraint_solver_lns::LifecycleEvent::Start(_)
            | constraint_solver_lns::LifecycleEvent::Terminal(_) => None,
        })
    {
        write_line(format_args!(
            "  first composed phase work present={}",
            transaction.phase_work.is_some()
        ))?;
    }
    Ok(())
}

fn assert_singleton_replay(
    direct: &constraint_solver_lns::TerminalResult<
        WalkthroughConfiguration,
        ScheduleProblem,
        NoPolicy,
        Recorder,
    >,
    singleton: &constraint_solver_lns::TerminalResult<
        WalkthroughConfiguration,
        ScheduleProblem,
        Policy,
        Recorder,
    >,
) {
    assert_eq!(
        direct.best.score(),
        singleton.best.score(),
        "singleton portfolio must preserve the direct best score"
    );
    assert_eq!(
        direct.current.score(),
        singleton.current.score(),
        "singleton portfolio must preserve the direct current score"
    );
    assert_eq!(
        direct.rng, singleton.rng,
        "singleton replay must preserve RNG"
    );
    assert_eq!(
        direct.iterations, singleton.iterations,
        "singleton replay must preserve iterations"
    );
    let direct_transactions = direct
        .recorder()
        .events()
        .iter()
        .filter_map(|event| match event {
            constraint_solver_lns::LifecycleEvent::Transaction(transaction) => Some(transaction),
            constraint_solver_lns::LifecycleEvent::Start(_)
            | constraint_solver_lns::LifecycleEvent::Terminal(_) => None,
        });
    let singleton_transactions =
        singleton
            .recorder()
            .events()
            .iter()
            .filter_map(|event| match event {
                constraint_solver_lns::LifecycleEvent::Transaction(transaction) => {
                    Some(transaction)
                }
                constraint_solver_lns::LifecycleEvent::Start(_)
                | constraint_solver_lns::LifecycleEvent::Terminal(_) => None,
            });
    for (direct_transaction, singleton_transaction) in
        direct_transactions.zip(singleton_transactions)
    {
        assert_eq!(
            direct_transaction.outcome, singleton_transaction.outcome,
            "singleton portfolio must preserve transaction outcome"
        );
        assert_eq!(
            direct_transaction.phase_work, singleton_transaction.phase_work,
            "singleton portfolio must preserve composed phase work"
        );
        assert_eq!(
            direct_transaction.remaining, singleton_transaction.remaining,
            "singleton portfolio must preserve remaining work"
        );
        assert!(
            singleton_transaction.selected_operator.is_some(),
            "singleton portfolio must retain selected-operator evidence"
        );
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let iterations = NonZeroU64::new(4).ok_or("walkthrough iterations must be nonzero")?;
    let configuration = WalkthroughConfiguration {
        seed: 23,
        iterations,
    };

    let first = portfolio_engine(configuration, FirstSelector, false).run_to_terminal();
    let second = portfolio_engine(configuration, SecondSelector, false).run_to_terminal();
    report_selected("first-policy", &first)?;
    report_selected("second-policy", &second)?;

    let direct = direct_engine(configuration).run_to_terminal();
    let singleton = portfolio_engine(configuration, FirstSelector, true).run_to_terminal();
    assert_singleton_replay(&direct, &singleton);
    write_line(format_args!(
        "singleton replay: direct and one-member portfolio outcomes/work agree"
    ))?;
    Ok(())
}
