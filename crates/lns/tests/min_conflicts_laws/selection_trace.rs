// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::cell::RefCell;

use super::*;

/// A fixture that records repair order while empty menus prevent tie-break draws.
struct SelectionTrace {
    variables: u32,
    conflicted: Vec<VariableId>,
    selected: RefCell<Vec<VariableId>>,
    inventory: ChainInventory,
}

impl Problem for SelectionTrace {
    type State = Vec<u8>;
    type Quality = NoQuality;
    type Evaluation = ConflictEvaluation<NoQuality>;
    type Inventory = ChainInventory;
    type StateKey = Vec<u8>;
    type Menu = Vec<ChainAction>;
    type ActionEvidence = ChainAction;
    type CandidateEvidence = ChainCandidate;
    type RequestAtom = ChainAction;
    type RealizedAtom = VariableId;
    type DecisionAtom = VariableId;
    type DecisionValue = u8;
    type RealizationValidationError = PhaseFailure;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &self.inventory
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn evaluate_with_work(
        &self,
        _state: &Self::State,
        _context: EvaluationContext,
    ) -> (Self::Evaluation, CountedWork) {
        let conflicts = self
            .conflicted
            .iter()
            .copied()
            .map(|variable| constraint_solver_lns::Conflict::new(vec![variable]))
            .collect();
        (
            ConflictEvaluation::new(ConflictSet::new(self.variables, conflicts), NoQuality),
            CountedWork(1),
        )
    }

    fn requested_scope(&self, action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(*action)
    }

    fn legal_menu(&self, state: &EvaluatedState<Self>) -> Self::Menu {
        (1..=state.state().len())
            .filter_map(std::num::NonZeroUsize::new)
            .map(DestroySize::new)
            .map(|destroy| ChainAction { destroy })
            .collect()
    }

    fn validate_candidate_submission(
        &self,
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        support_chain::validate_submission::<Self>(current, facts.attempted().candidate(), state)
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        _candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), CountedWork, Self::FinalValidationError> {
        PhaseExecution::completed((), CountedWork(1))
    }
}

impl DestroyActionProblem for SelectionTrace {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        action.destroy
    }
}

impl MinConflictsProblem for SelectionTrace {
    type Value = u8;

    fn candidates(&self, _state: &[u8], variable: VariableId, _menu: &mut Vec<u8>) {
        self.selected.borrow_mut().push(variable);
    }

    fn conflicts_incident_to(
        &self,
        _state: &[u8],
        _variable: VariableId,
        _scope_values: &mut Vec<u8>,
    ) -> u32 {
        0
    }

    fn candidate_evidence(
        &self,
        repaired: &[VariableId],
        state: &[Self::Value],
    ) -> Self::CandidateEvidence {
        ChainCandidate {
            assignments: repaired
                .iter()
                .map(|variable| {
                    (
                        *variable,
                        state[usize::try_from(variable.0).expect("fixture variable fits usize")],
                    )
                })
                .collect(),
        }
    }

    support_chain::chain_min_conflicts_work!();
}

fn trace_selection<S>(
    seed: u64,
    selector: S,
    conflicted: Vec<VariableId>,
) -> (Vec<VariableId>, u128)
where
    S: SelectFreed<SelectionTrace>,
{
    let problem = SelectionTrace {
        variables: 8,
        conflicted,
        selected: RefCell::new(Vec::new()),
        inventory: ChainInventory {
            cells: 8,
            values: 1,
        },
    };
    let current = RunSetupEvaluation::evaluate(&problem, vec![0; 8])
        .into_parts()
        .0;
    let mut rng = DeterministicRng::new(seed).fork("p3a-selection-law");
    let repair = MinConflictsRepair::new(selector);
    let proposal = repair_once(&repair, &problem, &current, destroy_size(3), &mut rng);
    assert!(
        matches!(proposal, RepairResult::Candidate { materialized, .. } if materialized.state == vec![0; 8]),
        "empty menus expose selection order without changing the state",
    );
    (problem.selected.into_inner(), rng.draws())
}

#[test]
fn freed_rules_replay_selected_order_and_rng_position_for_pool_larger_than_k() {
    let cases = [
        (0_u64, [4, 1, 2], [7, 2, 3]),
        (1_u64, [4, 3, 6], [7, 5, 3]),
        (2_u64, [6, 7, 2], [7, 5, 3]),
        (3_u64, [6, 1, 4], [0, 2, 7]),
    ];
    for (seed, random_order, conflicted_order) in cases {
        let random = trace_selection(seed, RandomK, Vec::new());
        let conflicted =
            trace_selection(seed, ConflictedK, [0, 2, 3, 5, 7].map(VariableId).to_vec());
        assert_eq!(random, (random_order.map(VariableId).to_vec(), 5));
        assert_eq!(conflicted, (conflicted_order.map(VariableId).to_vec(), 2));
    }
}
