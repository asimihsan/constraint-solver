// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Laws for the canonical graph-colouring portfolio lifecycle.

use constraint_solver_example_lns_graph_coloring::instances::queen;
use constraint_solver_example_lns_graph_coloring::{
    GraphColouring, UniformPortfolioPolicy, colour, colour_portfolio, monochrome_start,
    portfolio_engine,
};
use constraint_solver_lns::{
    ConflictedK, CountedPrecondition, CountedWork, DestroySchedule, DestroySize, LifecycleEvent,
    LnsProposer, MinConflictsRepair, NoPolicy, OperatorEntry, PhaseFailure, PhaseFailureCode,
    ProposalContext, ProposalData, ProposalMenu, Propose, RandomK, RecordingRecorder, Repair,
    ReproducibleRng as _, SearchPolicyState, TransactionOutcome,
};
use constraint_solver_lns_evidence::{WorkIntegrity, analyze_counted_run_with_work};

type Recorder = RecordingRecorder<
    constraint_solver_example_lns_graph_coloring::ColourConfiguration,
    GraphColouring,
>;
type RootPolicy = SearchPolicyState<DestroySchedule, NoPolicy>;

fn conflicted_entry(name: &str) -> OperatorEntry<GraphColouring, DestroySize> {
    let repair = MinConflictsRepair::new(ConflictedK);
    let workspace =
        <MinConflictsRepair<ConflictedK> as Repair<GraphColouring>>::new_workspace(&repair);
    OperatorEntry::new(name, LnsProposer::new(repair, workspace))
}

fn random_entry(name: &str) -> OperatorEntry<GraphColouring, DestroySize> {
    let repair = MinConflictsRepair::new(RandomK);
    let workspace = <MinConflictsRepair<RandomK> as Repair<GraphColouring>>::new_workspace(&repair);
    OperatorEntry::new(name, LnsProposer::new(repair, workspace))
}

fn transactions<Policy>(
    result: &constraint_solver_lns::TerminalResult<
        constraint_solver_example_lns_graph_coloring::ColourConfiguration,
        GraphColouring,
        Policy,
        Recorder,
    >,
) -> Vec<&constraint_solver_lns::TransactionEvent<GraphColouring>> {
    result
        .recorder()
        .events()
        .iter()
        .filter_map(|event| match event {
            LifecycleEvent::Transaction(transaction) => Some(transaction.as_ref()),
            LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
        })
        .collect()
}

#[test]
fn singleton_portfolio_is_a_no_arbitration_work_equivalent_path() {
    let problem = GraphColouring::new(queen(5), 3);
    let initial = monochrome_start(problem.graph().order());
    let direct = colour()
        .problem(problem.clone())
        .initial(initial.clone())
        .selector(ConflictedK)
        .destroy_vertices(2)
        .iterations(8)
        .seed(19)
        .recorder(Recorder::default())
        .call();
    let portfolio = colour_portfolio()
        .problem(problem)
        .initial(initial)
        .entries(vec![conflicted_entry("conflicted-k")])
        .selector(UniformPortfolioPolicy)
        .destroy_vertices(2)
        .iterations(8)
        .seed(19)
        .recorder(Recorder::default())
        .call();

    assert_eq!(direct.best.state(), portfolio.best.state());
    assert_eq!(
        direct.rng, portfolio.rng,
        "singleton arbitration draws nothing"
    );
    let direct_transactions = transactions(&direct);
    let portfolio_transactions = transactions(&portfolio);
    assert_eq!(direct_transactions.len(), portfolio_transactions.len());
    for (direct_event, portfolio_event) in direct_transactions.iter().zip(&portfolio_transactions) {
        assert_eq!(direct_event.outcome, portfolio_event.outcome);
        assert_eq!(direct_event.phase_work, portfolio_event.phase_work);
        let selected = portfolio_event
            .selected_operator
            .as_ref()
            .expect("every dispatched portfolio transaction is attributed");
        assert_eq!(selected.ordinal().get(), 0);
        assert_eq!(selected.operator().as_str(), "conflicted-k");
        assert_eq!(selected.selection_rng(), None);
    }
}

#[test]
fn multi_member_dispatch_records_engine_minted_attribution() {
    let problem = GraphColouring::new(queen(5), 3);
    let initial = monochrome_start(problem.graph().order());
    let result = colour_portfolio()
        .problem(problem)
        .initial(initial)
        .entries(vec![
            conflicted_entry("conflicted-k"),
            random_entry("random-k"),
        ])
        .selector(UniformPortfolioPolicy)
        .destroy_vertices(2)
        .iterations(4)
        .seed(23)
        .recorder(Recorder::default())
        .call();
    let observed: Vec<_> = transactions(&result)
        .iter()
        .map(|transaction| {
            let selected = transaction.selected_operator.as_ref().expect("attribution");
            (selected.ordinal().get(), selected.operator().as_str())
        })
        .collect();
    assert_eq!(
        observed,
        [
            (0, "conflicted-k"),
            (1, "random-k"),
            (1, "random-k"),
            (0, "conflicted-k")
        ]
    );
    let expected_stream = constraint_solver_lns::DeterministicRng::new(23)
        .fork("portfolio-selection")
        .stream_id()
        .clone();
    for (index, transaction) in transactions(&result).iter().enumerate() {
        let evidence = transaction
            .selected_operator
            .as_ref()
            .and_then(|selected| selected.selection_rng())
            .expect("multi-member arbitration records its child stream");
        assert_eq!(evidence.stream_id, expected_stream);
        assert_ne!(evidence.stream_id, result.rng.stream_id);
        assert_eq!(evidence.draws, u128::try_from(index + 1).unwrap());
    }
}

#[test]
fn portfolio_replays_exact_events_from_the_same_seed() {
    fn run() -> constraint_solver_lns::TerminalResult<
        constraint_solver_example_lns_graph_coloring::ColourConfiguration,
        GraphColouring,
        RootPolicy,
        Recorder,
    > {
        let problem = GraphColouring::new(queen(5), 3);
        let initial = monochrome_start(problem.graph().order());
        colour_portfolio()
            .problem(problem)
            .initial(initial)
            .entries(vec![
                conflicted_entry("conflicted-k"),
                random_entry("random-k"),
            ])
            .selector(UniformPortfolioPolicy)
            .destroy_vertices(2)
            .iterations(4)
            .seed(37)
            .recorder(Recorder::default())
            .call()
    }

    let first = run();
    let second = run();
    assert_eq!(first.rng, second.rng);
    assert_eq!(first.best.state(), second.best.state());
    assert_eq!(first.recorder().events(), second.recorder().events());
}

#[test]
fn portfolio_child_stream_replays_identically_across_pause_resume() {
    let build = || {
        let problem = GraphColouring::new(queen(5), 3);
        portfolio_engine(
            problem.clone(),
            monochrome_start(problem.graph().order()),
            vec![conflicted_entry("conflicted-k"), random_entry("random-k")],
            UniformPortfolioPolicy,
            constraint_solver_example_lns_graph_coloring::ColourConfiguration {
                destroy_vertices: 2,
                iterations: 4,
                seed: 53,
            },
            Recorder::default(),
        )
    };
    let uninterrupted = build().run_to_terminal();
    let mut paused = build();
    for _ in 0_usize..3_usize {
        paused = match paused.advance(constraint_solver_lns::IterationGrant::iterations(
            std::num::NonZeroU64::new(1).unwrap(),
        )) {
            constraint_solver_lns::Advance::Paused(engine) => engine,
            constraint_solver_lns::Advance::Terminal(_) => panic!("budget should remain"),
        };
    }
    let resumed = paused.run_to_terminal();
    assert_eq!(
        uninterrupted.recorder().events(),
        resumed.recorder().events()
    );
    assert_eq!(uninterrupted.rng, resumed.rng);
}

#[test]
fn multi_member_engine_evidence_replays_counted_work() {
    let problem = GraphColouring::new(queen(5), 3);
    let evidence = colour_portfolio()
        .problem(problem.clone())
        .initial(monochrome_start(problem.graph().order()))
        .entries(vec![
            conflicted_entry("conflicted-k"),
            random_entry("random-k"),
        ])
        .selector(UniformPortfolioPolicy)
        .destroy_vertices(2)
        .iterations(4)
        .seed(23)
        .recorder(
            constraint_solver_example_lns_graph_coloring::evidence::GraphEvidenceRecorder::new(),
        )
        .call()
        .into_recorder()
        .finish()
        .expect("engine-origin evidence is complete");

    let analysis = analyze_counted_run_with_work(&evidence)
        .expect("the counted work policy replays this engine-origin run");
    assert_eq!(analysis.work_integrity(), WorkIntegrity::Replayed);
    assert!(analysis.phases().available);
    assert_eq!(analysis.portfolio().operators.len(), 2);
    assert_eq!(analysis.portfolio().unattributed_transactions, 0);
    assert_eq!(analysis.actions().len(), 1);
    assert_eq!(analysis.actions()[0].selected, 4);
    assert!(matches!(
        analysis.work().remaining(),
        constraint_solver_lns_evidence::RemainingSnapshots::Counted(_)
    ));
}

struct FailedSelection;

impl Propose<GraphColouring> for FailedSelection {
    type PolicyView = DestroySize;

    fn propose<'menu>(
        &mut self,
        _context: ProposalContext<'_, GraphColouring, DestroySize>,
        menu: ProposalMenu<'menu, GraphColouring>,
    ) -> ProposalData<'menu, GraphColouring> {
        menu.failed(
            CountedWork(3),
            PhaseFailure::new(PhaseFailureCode::ProducerRejected, 41),
        )
        .finish_empty()
    }
}

struct OverflowingSelection;

impl Propose<GraphColouring> for OverflowingSelection {
    type PolicyView = DestroySize;

    fn propose<'menu>(
        &mut self,
        _context: ProposalContext<'_, GraphColouring, DestroySize>,
        menu: ProposalMenu<'menu, GraphColouring>,
    ) -> ProposalData<'menu, GraphColouring> {
        menu.failed(
            CountedWork(u64::MAX),
            PhaseFailure::new(PhaseFailureCode::ProducerRejected, 43),
        )
        .finish_empty()
    }
}

struct UnavailableSelection;

impl Propose<GraphColouring> for UnavailableSelection {
    type PolicyView = DestroySize;

    fn propose<'menu>(
        &mut self,
        _context: ProposalContext<'_, GraphColouring, DestroySize>,
        menu: ProposalMenu<'menu, GraphColouring>,
    ) -> ProposalData<'menu, GraphColouring> {
        menu.unavailable(CountedPrecondition(47)).finish_empty()
    }
}

#[test]
fn post_selection_terminal_keeps_operator_attribution_and_exact_work() {
    let problem = GraphColouring::new(queen(4), 3);
    let initial = monochrome_start(problem.graph().order());
    let result = colour_portfolio()
        .problem(problem)
        .initial(initial)
        .entries(vec![OperatorEntry::new(
            "failed-selection",
            FailedSelection,
        )])
        .selector(UniformPortfolioPolicy)
        .destroy_vertices(1)
        .iterations(1)
        .seed(29)
        .recorder(Recorder::default())
        .call();
    let transaction = transactions(&result)[0];
    assert!(matches!(transaction.outcome, TransactionOutcome::Passed(_)));
    assert_eq!(
        transaction
            .selected_operator
            .as_ref()
            .expect("failed member remains attributed")
            .operator()
            .as_str(),
        "failed-selection"
    );
    let selection = transaction
        .phase_work
        .as_ref()
        .expect("complete receipt")
        .selection();
    assert!(matches!(
        selection.outcome(),
        constraint_solver_lns::work::PhaseWorkOutcome::Executed {
            used: CountedWork(3),
            disposition: constraint_solver_lns::work::ExecutionDisposition::Failed(_),
        }
    ));
}

#[test]
fn composition_rejection_retains_both_work_operands_and_operator() {
    let problem = GraphColouring::new(queen(4), 3);
    let initial = monochrome_start(problem.graph().order());
    let result = colour_portfolio()
        .problem(problem)
        .initial(initial)
        .entries(vec![
            OperatorEntry::new("control", FailedSelection),
            OperatorEntry::new("overflow", OverflowingSelection),
        ])
        .selector(UniformPortfolioPolicy)
        .destroy_vertices(1)
        .iterations(1)
        .seed(31)
        .recorder(Recorder::default())
        .call();
    let transaction = transactions(&result)[0];
    assert_eq!(
        transaction
            .selected_operator
            .as_ref()
            .expect("rejected composition remains attributed")
            .operator()
            .as_str(),
        "overflow"
    );
    let constraint_solver_lns::ProposalTerminalFacts::SelectionCompositionRejected {
        error, ..
    } = transaction.terminal.as_ref().expect("lossless terminal")
    else {
        panic!("selection composition must have its dedicated terminal evidence");
    };
    assert_eq!(
        error.arbitration,
        constraint_solver_lns::CountedSelectionArbitration(2)
    );
    assert_eq!(error.member, CountedWork(u64::MAX));
}

#[test]
fn unavailable_member_charges_only_exact_arbitration_work_once() {
    let problem = GraphColouring::new(queen(4), 3);
    let initial = monochrome_start(problem.graph().order());
    let result = colour_portfolio()
        .problem(problem)
        .initial(initial)
        .entries(vec![
            OperatorEntry::new("unavailable-a", UnavailableSelection),
            OperatorEntry::new("unavailable-b", UnavailableSelection),
        ])
        .selector(UniformPortfolioPolicy)
        .destroy_vertices(1)
        .iterations(1)
        .seed(47)
        .recorder(Recorder::default())
        .call();
    let transaction = transactions(&result)[0];
    let selected = transaction.selected_operator.as_ref().expect("attribution");
    let arbitration = u64::from(selected.ordinal().get()) + 1;
    let selection = transaction
        .phase_work
        .as_ref()
        .expect("executed-unavailable receipt")
        .selection();
    assert!(matches!(
        selection.outcome(),
        constraint_solver_lns::work::PhaseWorkOutcome::ExecutedUnavailable {
            used: CountedWork(used),
            cause: constraint_solver_lns::work::PhaseUnavailableCause::PreconditionFailed(
                CountedPrecondition(47)
            ),
        } if *used == arbitration
    ));
    assert_eq!(
        transaction.remaining.selection(),
        &CountedWork(65 - arbitration)
    );
}
