// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::{CountNoops, NoopMeter, StudySink};
use constraint_solver_lns::{
    AcceptancePolicy, CandidateFacts, CandidateValidationError, CandidateValidationErrorData,
    ChangedValue, CountedWork, CountedWorkSpec, DestroyActionProblem, DestroySchedule, DestroySize,
    DeterministicRng, Engine, EvaluatedCandidateFacts, EvaluatedState, Evaluation as _,
    EvaluationContext, FeasibilityFirstScore, IterationBudget, LnsProposer, NoQuality, Observers,
    OrderedValues, PhaseExecution, PhaseFailure, PhaseFailureCode, Problem, RelationEdge,
    RelationEdges, Repair, RepairResult, RepairSelection, RunSequence, RunSetupEvaluation,
    StoppingRule, TerminalCause, ValidationUsed, ViolationCount,
};
use std::num::{NonZeroU64, NonZeroUsize};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Countdown;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Action(DestroySize);
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Candidate {
    from: u32,
    to: u32,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ValidationError;
impl Countdown {
    fn evaluate(state: u32) -> FeasibilityFirstScore<NoQuality> {
        FeasibilityFirstScore::new(ViolationCount::new(state), NoQuality)
    }
}
impl Problem for Countdown {
    type State = u32;
    type Quality = NoQuality;
    type Evaluation = FeasibilityFirstScore<NoQuality>;
    type Inventory = ();
    type StateKey = u32;
    type Menu = Vec<Action>;
    type ActionEvidence = Action;
    type CandidateEvidence = Candidate;
    type RequestAtom = usize;
    type RealizedAtom = usize;
    type DecisionAtom = usize;
    type DecisionValue = u32;
    type RealizationValidationError = ValidationError;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;
    fn inventory(&self) -> &() {
        &()
    }
    fn state_key<'state>(&self, state: &'state u32) -> &'state u32 {
        state
    }
    fn legal_menu(&self, _: &EvaluatedState<Self>) -> Vec<Action> {
        vec![Action(DestroySize::new(NonZeroUsize::MIN))]
    }
    fn requested_scope(&self, action: &Action) -> OrderedValues<usize> {
        OrderedValues::singleton(action.0.get())
    }
    fn evaluate_with_work(
        &self,
        state: &u32,
        _: EvaluationContext,
    ) -> (
        Self::Evaluation,
        constraint_solver_lns::EvaluationUsed<Self>,
    ) {
        (Self::evaluate(*state), CountedWork(1))
    }
    fn validate_candidate_submission(
        &self,
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &u32,
    ) -> Result<(), CandidateValidationError<Self>> {
        (facts.attempted().candidate().from == *current.state()
            && facts.attempted().candidate().to == *state)
            .then_some(())
            .ok_or(CandidateValidationErrorData::Realization(ValidationError))
    }
    fn validate_evaluated_candidate(
        &self,
        _: &EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), ValidationUsed<Self>, PhaseFailure> {
        if candidate.evaluation().score() == Self::evaluate(*candidate.state()).score() {
            PhaseExecution::completed((), CountedWork(1))
        } else {
            PhaseExecution::failed(
                CountedWork(1),
                PhaseFailure::new(PhaseFailureCode::OutputRejected, 0),
            )
        }
    }
}
impl DestroyActionProblem for Countdown {
    fn destroy_size(&self, action: &Action) -> DestroySize {
        action.0
    }
}

fn candidate(
    current: &EvaluatedState<Countdown>,
    next: u32,
    requested: &OrderedValues<usize>,
    evidence: Candidate,
) -> RepairResult<Countdown> {
    let realized_values = OrderedValues::singleton(0_usize);
    let req = RelationEdges::try_new(
        vec![RelationEdge::new(*requested.get(0).unwrap(), 0)],
        requested,
        &realized_values,
    )
    .unwrap();
    let realized = constraint_solver_lns::RealizedRepair {
        facts: constraint_solver_lns::RealizationFacts {
            realized: realized_values,
            requested_to_realized: req,
        },
        used: CountedWork(1),
    };
    let constructed = constraint_solver_lns::ConstructedRepair {
        realized,
        used: CountedWork(1),
    };
    let attempted = constraint_solver_lns::AttemptedRepair {
        constructed,
        evidence,
        used: CountedWork(1),
    };
    let (changed, relation) = if next == *current.state() {
        let changed = OrderedValues::try_new(Vec::new()).unwrap();
        (
            changed.clone(),
            RelationEdges::try_new(Vec::new(), &changed, &OrderedValues::singleton(0_usize))
                .unwrap(),
        )
    } else {
        let change = ChangedValue::try_new(0_usize, *current.state(), next).unwrap();
        let changed = OrderedValues::singleton(change.clone());
        (
            changed.clone(),
            RelationEdges::try_new(
                vec![RelationEdge::new(change, 0)],
                &changed,
                &OrderedValues::singleton(0_usize),
            )
            .unwrap(),
        )
    };
    RepairResult::Candidate {
        attempted,
        materialized: constraint_solver_lns::MaterializationFacts {
            state: next,
            changed,
            changed_to_realized: relation,
        },
        used: CountedWork(1),
    }
}

struct StepDown;
struct Noop;
macro_rules! repair_impl {
    ($name:ty, $next:expr) => {
        impl Repair<Countdown> for $name {
            type Workspace = ();
            fn new_workspace(&self) {}
            fn select<'menu>(
                &self,
                context: constraint_solver_lns::SelectionContext<'menu, '_, Countdown>,
                _: &mut (),
            ) -> RepairSelection<'menu, Countdown>
            where
                Action: 'menu,
            {
                let constraint_solver_lns::SelectionContext { mut actions, .. } = context;
                actions.next().map_or(
                    RepairSelection::Unavailable {
                        cause: constraint_solver_lns::CountedPrecondition(0),
                    },
                    |action| RepairSelection::Selected {
                        action,
                        used: CountedWork(1),
                    },
                )
            }
            fn repair(
                &self,
                context: constraint_solver_lns::RepairContext<'_, Countdown>,
                _: &mut (),
            ) -> RepairResult<Countdown> {
                let constraint_solver_lns::RepairContext {
                    current, requested, ..
                } = context;
                let next = ($next)(current);
                candidate(
                    current,
                    next,
                    requested,
                    Candidate {
                        from: *current.state(),
                        to: next,
                    },
                )
            }
        }
    };
}
repair_impl!(StepDown, |current: &EvaluatedState<Countdown>| current
    .state()
    .saturating_sub(1));
repair_impl!(Noop, |current: &EvaluatedState<Countdown>| *current.state());
fn run<R: Repair<Countdown, Workspace = ()>>(
    repair: R,
    initial: u32,
) -> constraint_solver_lns::TerminalResult<&'static str, Countdown, DestroySchedule, StudySink> {
    Engine::builder()
        .started(RunSequence::new().start_run("instrumentation-test"))
        .problem(Countdown)
        .proposer(LnsProposer::new(repair, ()))
        .observers(Observers::new(
            DestroySchedule::fixed(DestroySize::new(NonZeroUsize::MIN)),
            StudySink::default(),
        ))
        .initial(initial)
        .budget(IterationBudget::iterations(NonZeroU64::MIN))
        .phase_work_budget(constraint_solver_lns::PhaseWorkBudget::from_components(
            constraint_solver_lns::PhaseWorkBudgetComponents {
                selection: CountedWork(10),
                realization: CountedWork(10),
                repair_construction: CountedWork(10),
                backend: CountedWork(10),
                materialization: CountedWork(10),
                evaluation: CountedWork(10),
                validation: CountedWork(10),
            },
        ))
        .rng(DeterministicRng::new(7))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal()
}
#[test]
fn noop_meter_and_sink_track_a_noop() {
    let meter = NoopMeter::new();
    let report = run(CountNoops::new(Noop, meter.clone()), 1);
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(meter.noops(), 1);
    assert_eq!(report.observers.recorder().decided(), 1);
}
#[test]
fn feasible_start_is_iteration_zero() {
    let current = RunSetupEvaluation::evaluate(&Countdown, 0).into_parts().0;
    assert_eq!(current.score().violations().get(), 0);
    let report = run(CountNoops::new(Noop, NoopMeter::new()), 0);
    assert_eq!(report.observers.recorder().target_iteration(), Some(0));
}
#[test]
fn first_feasible_candidate_is_one_based() {
    let report = run(StepDown, 1);
    assert_eq!(report.observers.recorder().target_iteration(), Some(1));
}
