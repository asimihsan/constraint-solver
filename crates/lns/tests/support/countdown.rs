// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Frozen LNS v2 facts for the shared countdown fixture.

use std::num::NonZeroUsize;

use constraint_solver_lns::{
    AttemptedRepair, CandidateFacts, CandidateValidationError, CandidateValidationErrorData,
    ChangedValue, ConstructedRepair, CountedWork, CountedWorkSpec, DestroyActionProblem,
    DestroySize, EvaluatedCandidateFacts, EvaluatedState, EvaluationContext, FeasibilityFirstScore,
    MaterializationFacts, NoQuality, OrderedValues, PhaseExecution, PhaseFailure, PhaseFailureCode,
    Problem, RealizationFacts, RealizedRepair, RelationEdge, RelationEdges, RepairResult,
    RepairSelection, ViolationCount,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CountdownInventory {
    lower_bound: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CountdownAction {
    destroy: DestroySize,
}

impl CountdownAction {
    pub(crate) const fn destroy(self) -> DestroySize {
        self.destroy
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CountdownCandidate {
    from: u32,
    to: u32,
}

impl CountdownCandidate {
    pub(crate) const fn transition(from: u32, to: u32) -> Self {
        Self { from, to }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Countdown;

impl Countdown {
    pub(crate) const fn evaluate(state: u32) -> FeasibilityFirstScore<NoQuality> {
        FeasibilityFirstScore::new(ViolationCount::new(state), NoQuality)
    }
}

impl Problem for Countdown {
    type State = u32;
    type Quality = NoQuality;
    type Evaluation = FeasibilityFirstScore<NoQuality>;
    type Inventory = CountdownInventory;
    type StateKey = u32;
    type Menu = Vec<CountdownAction>;
    type ActionEvidence = CountdownAction;
    type CandidateEvidence = CountdownCandidate;
    type RequestAtom = ();
    type RealizedAtom = ();
    type DecisionAtom = ();
    type DecisionValue = u32;
    type RealizationValidationError = PhaseFailure;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        const INVENTORY: CountdownInventory = CountdownInventory { lower_bound: 0 };
        &INVENTORY
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, state: &EvaluatedState<Self>) -> Self::Menu {
        let upper = usize::try_from((*state.state()).max(64)).expect("fixture state fits usize");
        (1..=upper)
            .filter_map(NonZeroUsize::new)
            .map(DestroySize::new)
            .map(|destroy| CountdownAction { destroy })
            .collect()
    }

    fn requested_scope(&self, _action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::try_new(vec![()]).expect("one request atom is unique")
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
        let changed = facts.relations().changed();
        let exact_changes = if current.state() == state {
            changed.is_empty()
        } else {
            changed.len() == 1
                && changed.get(0).is_some_and(|change| {
                    change.decision() == &()
                        && change.before() == current.state()
                        && change.after() == state
                })
        };
        (candidate.from == *current.state() && candidate.to == *state && exact_changes)
            .then_some(())
            .ok_or_else(|| {
                CandidateValidationErrorData::Realization(PhaseFailure::new(
                    PhaseFailureCode::OutputRejected,
                    u64::from(*state),
                ))
            })
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), CountedWork, Self::FinalValidationError> {
        if candidate.evaluation().violations().get() == *candidate.state() {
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

impl DestroyActionProblem for Countdown {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        action.destroy()
    }
}

pub(crate) fn select_countdown_action(
    destroy: DestroySize,
    mut actions: constraint_solver_lns::proposal::Actions<'_, Countdown>,
) -> RepairSelection<'_, Countdown> {
    let mut inspected = 0_u64;
    for action in &mut actions {
        inspected = inspected.saturating_add(1);
        if action.evidence().destroy() == destroy {
            return RepairSelection::Selected {
                action,
                used: CountedWork(inspected),
            };
        }
    }
    RepairSelection::Failed {
        used: CountedWork(inspected),
        failure: PhaseFailure::new(
            PhaseFailureCode::ProducerRejected,
            u64::try_from(destroy.get()).expect("fixture destroy size fits u64"),
        ),
    }
}

pub(crate) fn countdown_candidate_result(
    requested: &OrderedValues<()>,
    current: u32,
    next: u32,
) -> RepairResult<Countdown> {
    let realized_domain = OrderedValues::try_new(vec![()]).expect("one realized atom is unique");
    let requested_to_realized =
        RelationEdges::try_new(vec![RelationEdge::new((), ())], requested, &realized_domain)
            .expect("unit relation is valid");
    let realized = RealizedRepair {
        facts: RealizationFacts {
            realized: realized_domain,
            requested_to_realized,
        },
        used: CountedWork(1),
    };
    let attempted = AttemptedRepair {
        constructed: ConstructedRepair {
            realized,
            used: CountedWork(1),
        },
        evidence: CountdownCandidate::transition(current, next),
        used: CountedWork(1),
    };
    let changed = if current == next {
        OrderedValues::try_new(Vec::new()).expect("empty changed facts are unique")
    } else {
        OrderedValues::try_new(vec![
            ChangedValue::try_new((), current, next)
                .expect("different countdown values form a change"),
        ])
        .expect("one changed fact is unique")
    };
    let edges = changed
        .iter()
        .cloned()
        .map(|change| RelationEdge::new(change, ()))
        .collect();
    let changed_to_realized = RelationEdges::try_new(
        edges,
        &changed,
        &attempted.constructed.realized.facts.realized,
    )
    .expect("countdown changes belong to realized scope");
    RepairResult::Candidate {
        attempted,
        materialized: MaterializationFacts {
            state: next,
            changed,
            changed_to_realized,
        },
        used: CountedWork(1),
    }
}
