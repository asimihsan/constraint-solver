// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Engine-owned execution of one consuming proposal.

mod accepted;
mod candidate;
mod finish_candidate;
mod terminal;

use std::sync::Arc;

use crate::event::{
    EventRecorder, PolicyState, StateOccurrence, TransactionOrdinal, UnavailableActionEvidence,
};
use crate::proposal::{
    ProposalContext, ProposalData, ProposalDecision, ProposalMenu, ProposalRoot,
    ProposalTerminalFacts,
};
use crate::search::{CandidateFacts, EvaluatedState, Problem, Propose};
use crate::work::PhaseWorkVector;

use super::{Engine, TerminalCause};

pub(super) struct ValidatedTransaction<'menu, P: Problem> {
    transaction: TransactionOrdinal,
    started_from: StateOccurrence<P::StateKey>,
    inventory: Arc<P::Inventory>,
    unavailable: Vec<UnavailableActionEvidence<P>>,
    selected_operator: Option<crate::portfolio::SelectedOperatorEvidence>,
    proposal: ProposalData<'menu, P>,
}

impl<'menu, P: Problem> ValidatedTransaction<'menu, P> {
    pub(super) fn new(
        transaction: TransactionOrdinal,
        started_from: StateOccurrence<P::StateKey>,
        inventory: Arc<P::Inventory>,
        unavailable: Vec<UnavailableActionEvidence<P>>,
        selected_operator: Option<crate::portfolio::SelectedOperatorEvidence>,
        proposal: ProposalData<'menu, P>,
    ) -> Self {
        Self {
            transaction,
            started_from,
            inventory,
            unavailable,
            selected_operator,
            proposal,
        }
    }
}

pub(super) enum TransactionRan<P: Problem> {
    Charged,
    Exhausted(TerminalCause<P>),
}

struct AcceptedTransaction<P: Problem> {
    transaction: TransactionOrdinal,
    started_from: StateOccurrence<P::StateKey>,
    inventory: Arc<P::Inventory>,
    unavailable: Vec<UnavailableActionEvidence<P>>,
    selected_operator: Option<crate::portfolio::SelectedOperatorEvidence>,
    facts: CandidateFacts<P>,
    candidate_occurrence: StateOccurrence<P::StateKey>,
    state: P::State,
    evaluation: P::Evaluation,
    receipt: PhaseWorkVector<P::Work>,
    remaining: crate::work::PhaseWorkRemaining<P::Work>,
}

pub(super) fn run_transaction<Configuration, P, Proposer, Policy, Recorder>(
    engine: &mut Engine<Configuration, P, Proposer, Policy, Recorder>,
) -> TransactionRan<P>
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    let transaction_ordinal = next_transaction(engine);
    let legal_menu = legal_menu(engine);
    let data = match ProposalMenu::begin(
        proposal_root(
            &engine.binding,
            engine.problem.as_ref(),
            &engine.current_occurrence,
            &legal_menu,
        ),
        engine.phase_work_for_transaction(),
        &engine.work_binding,
    ) {
        crate::proposal::ProposalStep::Advanced(proposal_menu) => {
            let proposal = call_proposer(
                ProposalCall {
                    proposer: &mut engine.proposer,
                    problem: engine.problem.as_ref(),
                    current: &engine.current,
                    policy: engine.observers.policy.view(),
                    rng: &mut engine.rng,
                    transaction: transaction_ordinal,
                },
                proposal_menu,
            );
            engine.assert_inventory("after proposal construction");
            proposal
        }
        crate::proposal::ProposalStep::Terminal(terminal) => {
            let expected_root = proposal_root(
                &engine.binding,
                engine.problem.as_ref(),
                &engine.current_occurrence,
                &legal_menu,
            );
            let facts = project_terminal(
                &mut engine.next_state,
                engine.problem.as_ref(),
                &engine.inventory,
                terminal,
                &expected_root,
            );
            return finish_initial_terminal(engine, transaction_ordinal, facts);
        }
    };
    let expected_root = proposal_root(
        &engine.binding,
        engine.problem.as_ref(),
        &engine.current_occurrence,
        &legal_menu,
    );
    let validated = super::validation::validate_proposal(
        &expected_root,
        &engine.inventory,
        &engine.current_occurrence,
        transaction_ordinal,
        data,
    );
    engine.assert_inventory("after proposal validation");
    match validated.proposal.decision {
        ProposalDecision::Terminal { terminal } => {
            let facts = project_terminal(
                &mut engine.next_state,
                engine.problem.as_ref(),
                &engine.inventory,
                *terminal,
                &expected_root,
            );
            engine.assert_inventory("after proposal terminal projection");
            terminal::finish_terminal(
                engine,
                validated.transaction,
                validated.started_from,
                facts,
                validated.unavailable,
                validated.selected_operator,
            )
        }
        ProposalDecision::Candidate { submission } => {
            let result = candidate::mint_and_execute_candidate(
                &mut engine.next_state,
                engine.problem.as_ref(),
                &engine.inventory,
                &engine.current,
                *submission,
                &expected_root,
            );
            engine.assert_inventory("after candidate execution");
            finish_candidate::finish_candidate(
                engine,
                finish_candidate::CandidateContext::new(
                    validated.transaction,
                    validated.started_from,
                    validated.inventory,
                    validated.unavailable,
                    validated.selected_operator,
                ),
                result,
            )
        }
    }
}

fn proposal_root<'run, P: Problem>(
    binding: &'run crate::proposal::RunBinding,
    problem: &'run P,
    current_occurrence: &'run StateOccurrence<P::StateKey>,
    legal_menu: &'run P::Menu,
) -> ProposalRoot<'run, P> {
    ProposalRoot {
        binding,
        problem,
        inventory: problem.inventory(),
        current_key: &current_occurrence.key,
        menu: legal_menu,
        state: current_occurrence.ordinal,
    }
}

fn next_transaction<Configuration, P, Proposer, Policy, Recorder>(
    engine: &mut Engine<Configuration, P, Proposer, Policy, Recorder>,
) -> TransactionOrdinal
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    let ordinal = TransactionOrdinal::new(engine.next_transaction);
    assert!(
        engine.next_transaction < u64::MAX,
        "transaction ordinal space exhausted"
    );
    engine.next_transaction += 1;
    ordinal
}

fn legal_menu<Configuration, P, Proposer, Policy, Recorder>(
    engine: &Engine<Configuration, P, Proposer, Policy, Recorder>,
) -> P::Menu
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    engine.assert_inventory("before menu construction");
    let menu = engine.problem.legal_menu(&engine.current);
    engine.assert_inventory("after menu construction");
    menu
}

struct ProposalCall<'call, P: Problem, Proposer: Propose<P>> {
    proposer: &'call mut Proposer,
    problem: &'call P,
    current: &'call EvaluatedState<P>,
    policy: &'call Proposer::PolicyView,
    rng: &'call mut deterministic_rng::DeterministicRng,
    transaction: TransactionOrdinal,
}

fn call_proposer<'menu, P, Proposer>(
    call: ProposalCall<'_, P, Proposer>,
    menu: ProposalMenu<'menu, P>,
) -> ProposalData<'menu, P>
where
    P: Problem,
    Proposer: Propose<P>,
{
    call.proposer.propose(
        ProposalContext {
            problem: call.problem,
            current: call.current,
            policy: call.policy,
            rng: call.rng,
            transaction: call.transaction,
        },
        menu,
    )
}

fn finish_initial_terminal<Configuration, P, Proposer, Policy, Recorder>(
    engine: &mut Engine<Configuration, P, Proposer, Policy, Recorder>,
    transaction: TransactionOrdinal,
    facts: ProposalTerminalFacts<P>,
) -> TransactionRan<P>
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    engine.assert_inventory("after proposal terminal projection");
    terminal::finish_terminal(
        engine,
        transaction,
        engine.current_occurrence.clone(),
        facts,
        Vec::new(),
        None,
    )
}

fn project_terminal<P: Problem>(
    next_state: &mut u64,
    problem: &P,
    baseline_inventory: &P::Inventory,
    terminal: crate::proposal::ProposalTerminal<'_, P>,
    expected_root: &ProposalRoot<'_, P>,
) -> ProposalTerminalFacts<P> {
    terminal.into_facts(expected_root, |state| {
        mint_state(next_state, problem, baseline_inventory, state).ordinal
    })
}

pub(super) fn assert_inventory<P: Problem>(problem: &P, baseline: &P::Inventory, boundary: &str) {
    assert!(
        problem.inventory() == baseline,
        "the problem inventory must equal the run-start baseline {boundary}"
    );
}

pub(super) fn mint_state<P: Problem>(
    next_state: &mut u64,
    problem: &P,
    baseline_inventory: &P::Inventory,
    state: &P::State,
) -> StateOccurrence<P::StateKey> {
    let ordinal = crate::event::StateOrdinal::new(*next_state);
    assert!(*next_state < u64::MAX, "state ordinal space exhausted");
    *next_state += 1;
    let key = problem.state_key(state).clone();
    assert_inventory(problem, baseline_inventory, "after candidate state key");
    StateOccurrence::new(ordinal, key)
}
