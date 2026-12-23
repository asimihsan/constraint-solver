// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ConstInventoryProblem;

impl Problem for ConstInventoryProblem {
    type State = u32;
    type Quality = NoQuality;
    type Evaluation = FeasibilityFirstScore<NoQuality>;
    type Inventory = u32;
    type StateKey = u32;
    type Menu = Vec<Action>;
    type ActionEvidence = Action;
    type CandidateEvidence = Candidate;
    type RequestAtom = ();
    type RealizedAtom = ();
    type DecisionAtom = ();
    type DecisionValue = u32;
    type RealizationValidationError = PhaseFailure;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        const INVENTORY: u32 = 17;
        &INVENTORY
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, _state: &constraint_solver_lns::EvaluatedState<Self>) -> Self::Menu {
        Vec::new()
    }

    fn requested_scope(&self, _action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(())
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (
        Self::Evaluation,
        constraint_solver_lns::EvaluationUsed<Self>,
    ) {
        (
            FeasibilityFirstScore::new(ViolationCount::new(*state), NoQuality),
            CountedWork(1),
        )
    }

    fn validate_candidate_submission(
        &self,
        _current: &constraint_solver_lns::EvaluatedState<Self>,
        _facts: &CandidateFacts<Self>,
        _state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        Ok(())
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &constraint_solver_lns::EvaluatedState<Self>,
        _candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), ValidationUsed<Self>, Self::FinalValidationError> {
        PhaseExecution::completed((), CountedWork(1))
    }
}

struct Exhaust;

impl Propose<ConstInventoryProblem> for Exhaust {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        _context: ProposalContext<'_, ConstInventoryProblem, Self::PolicyView>,
        menu: ProposalMenu<'menu, ConstInventoryProblem>,
    ) -> ProposalData<'menu, ConstInventoryProblem> {
        menu.unavailable(CountedPrecondition(0)).finish_empty()
    }
}

#[test]
fn constant_inventory_projection_is_valid_under_optimized_assertions() {
    let mut runs = RunSequence::new();
    let result = Engine::builder()
        .started(runs.start_run("const inventory"))
        .problem(ConstInventoryProblem)
        .proposer(Exhaust)
        .observers(Observers::new(NoPolicy, NoopRecorder))
        .initial(1)
        .budget(IterationBudget::iterations(NonZeroU64::MIN))
        .phase_work_budget(phase_budget(1))
        .rng(DeterministicRng::new(1))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal();
    assert_eq!(result.cause, TerminalCause::BudgetExhausted);
}
