// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::{CounterAction, Producer, UnavailableCause, engine_with_budget};
use crate::proposal::{ProposalProgressFacts, ProposalTerminalFacts};
use crate::work::{CountedWork, PhaseWorkBudget, PhaseWorkBudgetComponents};
use crate::{LifecycleEvent, TerminalCause, TransactionOutcome};

#[test]
fn evaluation_exhaustion_mints_one_materialized_state_occurrence() {
    let receipt = PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(1),
        realization: CountedWork(1),
        repair_construction: CountedWork(1),
        backend: CountedWork(1),
        materialization: CountedWork(1),
        evaluation: CountedWork(0),
        validation: CountedWork(1),
    });
    let result = engine_with_budget(Producer::Success, 2, 1, receipt).run_to_terminal();
    let LifecycleEvent::Transaction(transaction) = &result.recorder().events()[1] else {
        panic!("materialized evaluation exhaustion emits a transaction")
    };
    let Some(ProposalTerminalFacts::Stopped { progress, .. }) = transaction.terminal.as_ref()
    else {
        panic!("evaluation exhaustion retains stopped terminal facts")
    };
    let ProposalProgressFacts::Materialized { state_ordinal, .. } = progress else {
        panic!("evaluation exhaustion follows materialization")
    };
    assert_eq!(state_ordinal.get(), 1);
    assert!(matches!(
        transaction.outcome,
        TransactionOutcome::Exhausted(_)
    ));
}

#[test]
fn retained_unavailable_action_survives_a_terminal_transition() {
    let result = super::engine(Producer::PriorUnavailable, 2, 1, 3).run_to_terminal();
    let LifecycleEvent::Transaction(transaction) = &result.recorder().events()[1] else {
        panic!("terminal proposal emits a transaction");
    };
    assert!(matches!(
        result.cause,
        TerminalCause::PhaseWorkAccountingRejected { .. }
    ));
    assert_eq!(transaction.unavailable.len(), 1);
    assert_eq!(transaction.unavailable[0].action, CounterAction::Decrement);
    assert_eq!(
        transaction.unavailable[0].cause,
        UnavailableCause::Inapplicable
    );
    assert!(matches!(
        transaction.outcome,
        TransactionOutcome::Exhausted(_)
    ));
}
