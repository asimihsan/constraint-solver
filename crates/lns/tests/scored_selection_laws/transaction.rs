// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Retained transaction laws for scored realization dispositions.

use std::num::NonZeroU64;

use constraint_solver_lns::work::{ExecutionDisposition, PhaseWorkOutcome};
use constraint_solver_lns::{
    AcceptancePolicy, CountedPrecondition, CountedWork, DestroySchedule, DeterministicRng, Engine,
    IterationBudget, LegalDomainTooSmall, LifecycleEvent, LnsProposer, Observers, OrderedValues,
    PassCause, PhaseFailure, PhaseFailureCode, PhaseWorkBudget, PhaseWorkBudgetComponents,
    ReadyScorer, RealizationFacts, RealizedRepair, RecordingRecorder, RelationEdge, RelationEdges,
    Repair, RepairContext, RepairResult, RepairSelection, RunSequence,
    ScoredRealizationDisposition, ScoredSelectionOutcome, ScoredSelectionWorkspace,
    ScorerPreflight, StoppingRule, TransactionOutcome, with_scored_variables,
};

use super::{Script, ScriptedScorer, destroy};
use crate::domain_support::{
    CountingProblem, CountingScoredAllowance, CountingScoredUsed, CountingScoredWorkSpec,
    CountingState,
};

struct RealizationPassRepair;

impl Repair<super::support::Countdown> for RealizationPassRepair {
    type Workspace = ();

    fn new_workspace(&self) -> Self::Workspace {}

    fn select<'menu>(
        &self,
        context: constraint_solver_lns::SelectionContext<'menu, '_, super::support::Countdown>,
        _workspace: &mut Self::Workspace,
    ) -> RepairSelection<'menu, super::support::Countdown>
    where
        super::support::CountdownAction: 'menu,
    {
        super::support::select_countdown_action(context.destroy, context.actions)
    }

    fn repair(
        &self,
        _context: RepairContext<'_, super::support::Countdown>,
        _workspace: &mut Self::Workspace,
    ) -> RepairResult<super::support::Countdown> {
        RepairResult::RealizationPassed {
            used: CountedWork(1),
        }
    }
}

#[test]
fn executed_realization_pass_is_distinct_in_retained_transaction_evidence() {
    let schedule = DestroySchedule::fixed(destroy(1));
    let report = super::support::fixture_engine(
        (LnsProposer::new(RealizationPassRepair, ()), schedule),
        3,
        1,
        17,
    )
    .run_to_terminal();
    let transaction = first_transaction(report.recorder().events());
    let TransactionOutcome::Passed(pass) = &transaction.outcome else {
        panic!("realization pass must be a charged pass")
    };
    assert_eq!(pass.cause(), PassCause::PhasePassed);
    let phase_work = transaction.phase_work.as_ref().expect("pass retains work");
    assert!(matches!(
        phase_work.realization().outcome(),
        PhaseWorkOutcome::Executed {
            used: CountedWork(1),
            disposition: ExecutionDisposition::Passed,
        }
    ));
}

struct ScoredRepair {
    scorer: ReadyScorer<ScriptedScorer>,
}

impl Repair<CountingProblem> for ScoredRepair {
    type Workspace = ScoredSelectionWorkspace<Vec<u32>>;

    fn new_workspace(&self) -> Self::Workspace {
        ScoredSelectionWorkspace::new(Vec::new())
    }

    fn select<'menu>(
        &self,
        context: constraint_solver_lns::SelectionContext<'menu, '_, CountingProblem>,
        _workspace: &mut Self::Workspace,
    ) -> RepairSelection<'menu, CountingProblem>
    where
        constraint_solver_lns::DestroySize: 'menu,
    {
        let mut inspected = 0_u64;
        for action in context.actions {
            inspected = inspected.saturating_add(1);
            if *action.evidence() == context.destroy {
                return RepairSelection::Selected {
                    action,
                    used: CountedWork(inspected),
                };
            }
        }
        RepairSelection::Failed {
            used: CountedWork(inspected),
            failure: PhaseFailure::new(PhaseFailureCode::ProducerRejected, inspected),
        }
    }

    fn repair(
        &self,
        context: RepairContext<'_, CountingProblem>,
        workspace: &mut Self::Workspace,
    ) -> RepairResult<CountingProblem> {
        with_scored_variables(
            context.problem,
            context.current,
            &self.scorer,
            context.destroy,
            workspace,
            |outcome| match outcome {
                ScoredSelectionOutcome::Selected { work, .. } => {
                    let realized = OrderedValues::singleton(());
                    let relation = RelationEdges::try_new(
                        vec![RelationEdge::new((), ())],
                        context.requested,
                        &realized,
                    )
                    .expect("unit realization relation is valid");
                    RepairResult::RepairConstructionUnavailable {
                        realized: RealizedRepair {
                            facts: RealizationFacts {
                                realized,
                                requested_to_realized: relation,
                            },
                            used: CountingScoredUsed::new(work.into_evidence()),
                        },
                        cause: CountedPrecondition(0),
                    }
                }
                ScoredSelectionOutcome::Abstained { work } => RepairResult::RealizationPassed {
                    used: CountingScoredUsed::new(work.into_evidence()),
                },
                ScoredSelectionOutcome::Failed { work } => {
                    let failure = work.failure().clone();
                    RepairResult::RealizationFailed {
                        used: CountingScoredUsed::new(work.into_evidence()),
                        failure,
                    }
                }
                ScoredSelectionOutcome::DomainTooSmall { cause } => {
                    RepairResult::RealizationUnavailable { cause }
                }
            },
        )
    }
}

fn run_scored(
    script: Script,
    cardinality: usize,
) -> Vec<LifecycleEvent<&'static str, CountingProblem>> {
    let problem = CountingProblem::new();
    let state = CountingState::new(
        vec![
            constraint_solver_lns::VariableId(0),
            constraint_solver_lns::VariableId(1),
        ],
        2,
    );
    let repair = ScoredRepair {
        scorer: ScorerPreflight::<_, ()>::ready(ScriptedScorer {
            script,
            calls: std::cell::Cell::new(0),
        })
        .into_ready()
        .expect("fixture scorer is admitted"),
    };
    let schedule = DestroySchedule::fixed(destroy(cardinality));
    let mut runs = RunSequence::new();
    Engine::builder()
        .started(runs.start_run("scored transaction"))
        .problem(problem)
        .proposer(LnsProposer::new(
            repair,
            ScoredSelectionWorkspace::new(Vec::new()),
        ))
        .observers(Observers::new(schedule, RecordingRecorder::default()))
        .initial(state)
        .budget(IterationBudget::iterations(NonZeroU64::MIN))
        .phase_work_budget(PhaseWorkBudget::<CountingScoredWorkSpec>::from_components(
            PhaseWorkBudgetComponents {
                selection: CountedWork(8),
                realization: CountingScoredAllowance::new(8, 8, 8),
                repair_construction: CountedWork(8),
                backend: CountedWork(8),
                materialization: CountedWork(8),
                evaluation: CountedWork(8),
                validation: CountedWork(8),
            },
        ))
        .rng(DeterministicRng::new(7))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal()
        .recorder()
        .events()
        .to_vec()
}

fn first_transaction<'events, P: constraint_solver_lns::Problem>(
    events: &'events [LifecycleEvent<&'static str, P>],
) -> &'events constraint_solver_lns::TransactionEvent<P> {
    events
        .iter()
        .find_map(|event| match event {
            LifecycleEvent::Transaction(transaction) => Some(transaction),
            LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
        })
        .expect("one charged transaction is retained")
}

#[test]
fn actual_scorer_states_survive_the_transaction_receipt() {
    let selected = run_scored(
        Script::Scores(vec![
            constraint_solver_lns::VariableScoreRow::new(constraint_solver_lns::VariableId(1), 2.0),
            constraint_solver_lns::VariableScoreRow::new(constraint_solver_lns::VariableId(0), 1.0),
        ]),
        1,
    );
    let selected_work = first_transaction(&selected)
        .phase_work
        .as_ref()
        .expect("selected receipt retains work")
        .realization()
        .outcome();
    assert!(
        matches!(selected_work, PhaseWorkOutcome::Executed { used, disposition: ExecutionDisposition::Completed }
        if matches!(used.evidence().disposition(), ScoredRealizationDisposition::Selected))
    );

    let abstained = run_scored(Script::Abstain("low confidence"), 1);
    let abstained_work = first_transaction(&abstained)
        .phase_work
        .as_ref()
        .expect("abstention retains work")
        .realization()
        .outcome();
    assert!(
        matches!(abstained_work, PhaseWorkOutcome::Executed { used, disposition: ExecutionDisposition::Passed }
        if matches!(used.evidence().disposition(), ScoredRealizationDisposition::Abstained("low confidence")))
    );

    let failed = run_scored(Script::Fail("backend failed"), 1);
    let failed_work = first_transaction(&failed)
        .phase_work
        .as_ref()
        .expect("failure retains work")
        .realization()
        .outcome();
    assert!(
        matches!(failed_work, PhaseWorkOutcome::Executed { used, disposition: ExecutionDisposition::Failed(failure) }
        if matches!(used.evidence().disposition(), ScoredRealizationDisposition::Failed(retained) if retained == failure))
    );

    let too_small = run_scored(Script::Scores(Vec::new()), 3);
    let too_small_work = first_transaction(&too_small)
        .phase_work
        .as_ref()
        .expect("precondition retains receipt")
        .realization()
        .outcome();
    assert_eq!(
        too_small_work,
        &PhaseWorkOutcome::Unavailable(
            constraint_solver_lns::work::PhaseUnavailableCause::PreconditionFailed(
                LegalDomainTooSmall {
                    legal_count: 2,
                    requested: 3
                },
            ),
        )
    );
}
