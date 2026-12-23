// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact phase facts for the frozen scalar problem.

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FrozenAction {
    Decrement,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct FrozenCandidate {
    before: u32,
    after: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FrozenAtom {
    Counter,
}

pub(super) struct FrozenProblem {
    inventory: [u32; 1],
}

impl FrozenProblem {
    pub(super) const fn new() -> Self {
        Self { inventory: [0] }
    }

    pub(super) fn evaluate(state: u32) -> Score<Self> {
        FeasibilityFirstScore::new(ViolationCount::new(state), NoQuality)
    }
}

impl Problem for FrozenProblem {
    type State = u32;
    type Quality = NoQuality;
    type Evaluation = FeasibilityFirstScore<NoQuality>;
    type Inventory = [u32; 1];
    type StateKey = u32;
    type Menu = Vec<FrozenAction>;
    type ActionEvidence = FrozenAction;
    type CandidateEvidence = FrozenCandidate;
    type RequestAtom = FrozenAtom;
    type RealizedAtom = FrozenAtom;
    type DecisionAtom = FrozenAtom;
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

    fn legal_menu(&self, state: &EvaluatedState<Self>) -> Self::Menu {
        if *state.state() == 0 {
            Vec::new()
        } else {
            vec![FrozenAction::Decrement]
        }
    }

    fn requested_scope(&self, _action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(FrozenAtom::Counter)
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (Self::Evaluation, CountedWork) {
        (Self::evaluate(*state), CountedWork(1))
    }

    fn validate_candidate_submission(
        &self,
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        let candidate = facts.attempted().candidate();
        let relations = facts.relations();
        let expected_change =
            ChangedValue::try_new(FrozenAtom::Counter, candidate.before, candidate.after).map_err(
                |error| match error {
                    ChangedValueError::Unchanged { before, .. } => candidate_error(before),
                },
            )?;
        let valid = facts.attempted().action() == &FrozenAction::Decrement
            && candidate.before == *current.state()
            && candidate.after == *state
            && current.state().checked_sub(1) == Some(*state)
            && relations.requested().as_slice() == [FrozenAtom::Counter]
            && relations.realized().as_slice() == [FrozenAtom::Counter]
            && relations.changed().as_slice() == [expected_change];
        valid.then_some(()).ok_or_else(|| candidate_error(*state))
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), CountedWork, Self::FinalValidationError> {
        if candidate.evaluation().score() == Self::evaluate(*candidate.state()) {
            PhaseExecution::completed((), CountedWork(1))
        } else {
            PhaseExecution::failed(
                CountedWork(1),
                PhaseFailure::new(
                    PhaseFailureCode::OutputRejected,
                    u64::from(*candidate.state()),
                ),
            )
        }
    }
}

fn candidate_error(state: u32) -> CandidateValidationError<FrozenProblem> {
    CandidateValidationErrorData::Realization(PhaseFailure::new(
        PhaseFailureCode::OutputRejected,
        u64::from(state),
    ))
}

impl VariableSelectionDomain for FrozenProblem {
    fn legal_variables(&self, current: &EvaluatedState<Self>, out: &mut Vec<VariableId>) -> usize {
        if *current.state() > 0 {
            out.push(VariableId(0));
        }
        1
    }
}

impl DestroyActionProblem for FrozenProblem {
    fn destroy_size(&self, _action: &Self::ActionEvidence) -> DestroySize {
        DestroySize::new(NonZeroUsize::MIN)
    }
}

pub(super) struct FrozenProposer;

impl Propose<FrozenProblem> for FrozenProposer {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, FrozenProblem, Self::PolicyView>,
        menu: ProposalMenu<'menu, FrozenProblem>,
    ) -> ProposalData<'menu, FrozenProblem> {
        let Some(action) = menu.actions().next() else {
            return menu.unavailable(CountedPrecondition(0)).finish_empty();
        };
        let Some(next) = context.current().state().checked_sub(1) else {
            return menu
                .failed(
                    CountedWork(1),
                    PhaseFailure::new(PhaseFailureCode::ProducerRejected, 0),
                )
                .finish_empty();
        };
        let selected = advance_or_finish!(menu.select(action, CountedWork(1)));
        let realized_domain = OrderedValues::singleton(FrozenAtom::Counter);
        let requested_to_realized = RelationEdges::try_new(
            vec![RelationEdge::new(FrozenAtom::Counter, FrozenAtom::Counter)],
            selected.requested(),
            &realized_domain,
        )
        .expect("the singleton relation uses retained endpoints");
        let realized = advance_or_finish!(selected.realize(
            realized_domain,
            requested_to_realized,
            CountedWork(1)
        ));
        let constructed = advance_or_finish!(realized.repair_constructed(CountedWork(1)));
        let evidence = FrozenCandidate {
            before: *context.current().state(),
            after: next,
        };
        let attempted = advance_or_finish!(constructed.attempt(evidence, CountedWork(1)));
        let change = ChangedValue::try_new(FrozenAtom::Counter, evidence.before, evidence.after)
            .expect("the decrement changes the counter");
        let changed = OrderedValues::singleton(change.clone());
        let changed_to_realized = RelationEdges::try_new(
            vec![RelationEdge::new(change, FrozenAtom::Counter)],
            &changed,
            &OrderedValues::singleton(FrozenAtom::Counter),
        )
        .expect("the changed counter is realized");
        advance_or_finish!(attempted.materialize(
            next,
            changed,
            changed_to_realized,
            CountedWork(1)
        ))
        .propose_empty()
    }
}

pub(super) struct FrozenRepair;

impl Repair<FrozenProblem> for FrozenRepair {
    type Workspace = ();

    fn new_workspace(&self) -> Self::Workspace {}

    fn select<'menu>(
        &self,
        context: constraint_solver_lns::SelectionContext<'menu, '_, FrozenProblem>,
        _workspace: &mut Self::Workspace,
    ) -> RepairSelection<'menu, FrozenProblem>
    where
        FrozenAction: 'menu,
    {
        let constraint_solver_lns::SelectionContext {
            destroy,
            mut actions,
            ..
        } = context;
        let Some(action) = actions.next() else {
            return RepairSelection::Unavailable {
                cause: CountedPrecondition(u64::try_from(destroy.get()).unwrap_or(u64::MAX)),
            };
        };
        RepairSelection::Selected {
            action,
            used: CountedWork(1),
        }
    }

    fn repair(
        &self,
        context: constraint_solver_lns::RepairContext<'_, FrozenProblem>,
        _workspace: &mut Self::Workspace,
    ) -> RepairResult<FrozenProblem> {
        let constraint_solver_lns::RepairContext {
            current,
            destroy,
            requested,
            ..
        } = context;
        let step = u32::try_from(destroy.get()).expect("surface fixtures use small sizes");
        let Some(state) = current.state().checked_sub(step) else {
            return RepairResult::RealizationFailed {
                used: CountedWork(1),
                failure: PhaseFailure::new(PhaseFailureCode::ProducerRejected, u64::from(step)),
            };
        };
        candidate_result(requested, *current.state(), state)
    }
}

fn candidate_result(
    requested: &OrderedValues<FrozenAtom>,
    before: u32,
    after: u32,
) -> RepairResult<FrozenProblem> {
    let realized_domain = OrderedValues::singleton(FrozenAtom::Counter);
    let requested_to_realized = RelationEdges::try_new(
        vec![RelationEdge::new(FrozenAtom::Counter, FrozenAtom::Counter)],
        requested,
        &realized_domain,
    )
    .expect("the singleton relation uses retained endpoints");
    let realized = RealizationFacts {
        realized: realized_domain,
        requested_to_realized,
    };
    let change = ChangedValue::try_new(FrozenAtom::Counter, before, after)
        .expect("the decrement changes the counter");
    let changed = OrderedValues::singleton(change.clone());
    let changed_to_realized = RelationEdges::try_new(
        vec![RelationEdge::new(change, FrozenAtom::Counter)],
        &changed,
        &realized.realized,
    )
    .expect("the changed counter is realized");
    RepairResult::Candidate {
        attempted: AttemptedRepair {
            constructed: ConstructedRepair {
                realized: constraint_solver_lns::RealizedRepair {
                    facts: realized,
                    used: CountedWork(1),
                },
                used: CountedWork(1),
            },
            evidence: FrozenCandidate { before, after },
            used: CountedWork(1),
        },
        materialized: MaterializationFacts {
            state: after,
            changed,
            changed_to_realized,
        },
        used: CountedWork(1),
    }
}
