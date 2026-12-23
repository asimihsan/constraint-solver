// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::num::NonZeroU64;

use super::*;
use crate::{
    AcceptancePolicy, CountedSelectionArbitration, CountedWork, DeterministicRng, Engine,
    ExhaustedCause, ExhaustionCause, IterationBudget, NoPolicy, Observers, PhaseWorkBudget,
    PhaseWorkBudgetComponents, PolicyState, PolicyViewAdapter, ProposalSource, ReadOnlyPolicy,
    RecordingRecorder, RunSequence, SearchPolicyState, SearchPolicyView, StoppingRule,
    TransactionOutcome,
};

struct SecondSelector;

impl PortfolioSelectionPolicy<TestProblem> for SecondSelector {
    type PolicyView = ();
    type ArbitrationUsed = CountedSelectionArbitration;

    fn select<'portfolio, 'transaction>(
        &self,
        mut menu: OperatorMenu<'portfolio, 'transaction, TestProblem>,
        _policy: &(),
        _rng: &mut DeterministicRng,
    ) -> crate::OperatorSelectionResult<'portfolio, 'transaction, TestProblem, Self::ArbitrationUsed>
    {
        let _first = menu.next_capability().expect("first capability");
        let second = menu.next_capability().expect("second capability");
        menu.select(second, CountedSelectionArbitration(2))
    }
}

struct NestedDestroyState(SearchPolicyState<NoPolicy, NoPolicy>);

impl ReadOnlyPolicy for NestedDestroyState {
    type View = SearchPolicyView<NoPolicy, NoPolicy>;

    fn view(&self) -> &Self::View {
        self.0.view()
    }
}

impl PolicyState<&'static str, TestProblem> for NestedDestroyState {
    fn observe(&mut self, event: &crate::LifecycleEventFor<&'static str, TestProblem>) {
        self.0.observe(event);
    }
}

struct NestedDestroyUnitAdapter;

type NestedPolicy = SearchPolicyState<NestedDestroyState, NoPolicy>;
type NestedResult = crate::TerminalResult<
    &'static str,
    TestProblem,
    NestedPolicy,
    RecordingRecorder<&'static str, TestProblem>,
>;

impl PolicyViewAdapter<SearchPolicyView<NoPolicy, NoPolicy>> for NestedDestroyUnitAdapter {
    type MemberView = ();

    fn adapt<'view>(
        &self,
        root: &'view SearchPolicyView<NoPolicy, NoPolicy>,
    ) -> &'view Self::MemberView {
        root.destroy()
    }
}

fn nested_result(selection_allowance: u64) -> NestedResult {
    let inner = OperatorPortfolio::builder()
        .entries(vec![OperatorEntry::new("inner", TestOperator)])
        .selector(FirstSelector)
        .try_build()
        .expect("inner portfolio");
    let outer = OperatorPortfolio::builder()
        .entries(vec![
            OperatorEntry::new_with_adapter(
                "direct-control",
                TestOperator,
                NestedDestroyUnitAdapter,
            ),
            OperatorEntry::new("nested", ProposalSource::portfolio(inner)),
        ])
        .selector(SecondSelector)
        .try_build()
        .expect("outer portfolio");
    let one = CountedWork(1);
    Engine::builder()
        .started(RunSequence::new().start_run("nested portfolio"))
        .problem(TestProblem)
        .proposer(ProposalSource::portfolio(outer))
        .observers(Observers::new(
            SearchPolicyState::new(
                NestedDestroyState(SearchPolicyState::new(NoPolicy, NoPolicy)),
                NoPolicy,
            ),
            RecordingRecorder::default(),
        ))
        .initial(())
        .budget(IterationBudget::iterations(NonZeroU64::new(1).unwrap()))
        .phase_work_budget(PhaseWorkBudget::from_components(
            PhaseWorkBudgetComponents {
                selection: CountedWork(selection_allowance),
                realization: one,
                repair_construction: one,
                backend: one,
                materialization: one,
                evaluation: one,
                validation: one,
            },
        ))
        .rng(DeterministicRng::new(61))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal()
}

fn assert_nested_protocol(result: &crate::TransactionEvent<TestProblem>) {
    assert!(
        matches!(
            &result.outcome,
            TransactionOutcome::Exhausted(exhausted)
                if matches!(
                    exhausted.cause,
                    ExhaustedCause::Proposer(ExhaustionCause::ProtocolRejected(
                        crate::ProtocolRejection::NestedOperatorPortfolio
                    ))
                )
        ),
        "unexpected outcome: {:?}",
        result.outcome
    );
}

#[test]
fn nested_portfolio_charges_outer_arbitration_and_retains_typed_overflow() {
    let charged = nested_result(5);
    let crate::LifecycleEvent::Transaction(transaction) = &charged.recorder().events()[1] else {
        panic!("transaction evidence")
    };
    assert_nested_protocol(transaction);
    assert_eq!(transaction.remaining.selection(), &CountedWork(3));
    assert!(transaction.phase_work.is_some());

    let overflow = nested_result(1);
    let crate::LifecycleEvent::Transaction(overflow_transaction) = &overflow.recorder().events()[1]
    else {
        panic!("transaction evidence")
    };
    assert_nested_protocol(overflow_transaction);
    assert_eq!(overflow_transaction.remaining.selection(), &CountedWork(1));
    assert!(overflow_transaction.phase_work.is_none());
    assert!(matches!(
        overflow_transaction.terminal,
        Some(crate::ProposalTerminalFacts::AccountingRejected { .. })
    ));
}
