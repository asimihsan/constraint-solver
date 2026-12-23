// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Frozen selection, repair, and declared-problem contracts.

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FrozenScorer;

impl ScoreFreed<FrozenConflictProblem> for FrozenScorer {
    type Workspace = ();
    type ProjectionWork = u64;
    type ScorerWork = u64;
    type AbstentionCause = u8;
    type Failure = u16;

    fn score(
        &self,
        context: ScoringContext<'_, '_, FrozenConflictProblem>,
        _workspace: &mut Self::Workspace,
        rows: &mut Vec<VariableScoreRow>,
    ) -> ScorerInvocation<u64, u64, u8, u16> {
        let legal = context.legal();
        rows.extend(
            legal
                .iter()
                .map(|variable| VariableScoreRow::new(variable, 0.0_f64)),
        );
        let work = u64::try_from(legal.len()).expect("legal length fits work counter");
        ScorerInvocation::Scores {
            projection: work,
            scorer: work,
        }
    }
}

fn freeze_scorer_invocation(invocation: ScorerInvocation<u64, u64, u8, u16>) {
    match invocation {
        ScorerInvocation::Scores { projection, scorer }
        | ScorerInvocation::Abstained {
            projection, scorer, ..
        }
        | ScorerInvocation::Failed {
            projection, scorer, ..
        } => {
            let _: (u64, u64) = (projection, scorer);
        }
    }
}

fn freeze_scorer_preflight(preflight: ScorerPreflight<FrozenScorer, u32>) {
    match preflight {
        ScorerPreflight::Ready(ready) => {
            let _: &FrozenScorer = ready.get();
        }
        ScorerPreflight::RuntimeIncompatible(cause) => match cause {
            ScorerRuntimeIncompatibility::Checkpoint(value)
            | ScorerRuntimeIncompatibility::DeclaredFamilySchema(value)
            | ScorerRuntimeIncompatibility::Backend(value)
            | ScorerRuntimeIncompatibility::DeviceMetadata(value) => {
                let _: u32 = value;
            }
        },
    }
}

#[expect(
    clippy::type_complexity,
    reason = "the exact scorer function pointer freezes every public operand"
)]
fn freeze_scored_surface() {
    let preflight: ScorerPreflight<FrozenScorer, u32> = ScorerPreflight::ready(FrozenScorer);
    freeze_scorer_preflight(preflight);
    let _: ScoredSelectionWorkspace<()> = ScoredSelectionWorkspace::default();
    let _: ReadyScorer<FrozenScorer> = ScorerPreflight::<_, u32>::ready(FrozenScorer)
        .into_ready()
        .expect("ready constructor is admitted");
    freeze_scorer_invocation(ScorerInvocation::Abstained {
        cause: 3,
        projection: 5,
        scorer: 7,
    });
    let _: for<'state, 'domain> fn(
        &FrozenScorer,
        ScoringContext<'state, 'domain, FrozenConflictProblem>,
        &mut (),
        &mut Vec<VariableScoreRow>,
    ) -> ScorerInvocation<u64, u64, u8, u16> =
        <FrozenScorer as ScoreFreed<FrozenConflictProblem>>::score;

    let problem = FrozenConflictProblem;
    let setup = RunSetupEvaluation::evaluate(&problem, vec![0_u8, 0]);
    let scorer = ScorerPreflight::<_, u32>::ready(FrozenScorer)
        .into_ready()
        .expect("frozen scorer is admitted");
    let mut workspace = ScoredSelectionWorkspace::default();
    let _: usize = with_scored_variables(
        &problem,
        setup.evaluated(),
        &scorer,
        DestroySize::new(NonZeroUsize::MIN),
        &mut workspace,
        |outcome| match outcome {
            ScoredSelectionOutcome::Selected {
                selection, work, ..
            } => {
                let evidence: ScoredRealizationEvidence<u64, u64, ScoredResolverWork, u8, u16> =
                    work.into_evidence();
                let _: ScoredRealizationEvidence<u32, u32, u32, u8, u16> = evidence.map_work(
                    |value| u32::try_from(value).expect("frozen projection work fits"),
                    |value| u32::try_from(value).expect("frozen scorer work fits"),
                    |value| u32::try_from(value.inspected_rows).unwrap_or(u32::MAX),
                );
                selection.len()
            }
            ScoredSelectionOutcome::Abstained { .. }
            | ScoredSelectionOutcome::Failed { .. }
            | ScoredSelectionOutcome::DomainTooSmall { .. } => 0,
        },
    );
}

fn freeze_declared_engine(size: DestroySize) {
    let mut declared: CspProblem<u8> = CspProblem::new();
    let variables = declared.variables(2, vec![0_u8, 1]);
    declared.constraint(
        vec![variables[0], variables[1]],
        |values| matches!(values, [left, right] if left != right),
    );
    let phase_work_budget = PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(32),
        realization: CountedWork(32),
        repair_construction: CountedWork(32),
        backend: CountedWork(32),
        materialization: CountedWork(32),
        evaluation: DeclaredEvaluationAllowance {
            evaluations: 1,
            constraint_tests: 1,
            soft_objective_evaluations: 1,
        },
        validation: DeclaredValidationAllowance {
            validations: 1,
            decisions: 2,
            constraint_tests: 1,
            soft_objective_evaluations: 1,
            evaluation_comparisons: 1,
        },
    });
    let mut initial_rng = DeterministicRng::new(0).fork("initial-assignment");
    let initial = declared.random_assignment(&mut initial_rng);
    let repair = MinConflictsRepair::new(ConflictedK).metered(ProbeMeter::new());
    let workspace =
        <MinConflictsRepair<ConflictedK> as Repair<CspProblem<u8>>>::new_workspace(&repair);
    let proposer = LnsProposer::new(repair, workspace);
    let (_, _, stopping) = frozen_work_and_stopping();
    let _: TerminalResultFor<
        &'static str,
        CspProblem<u8>,
        DestroySchedule,
        constraint_solver_lns::NoopRecorder,
    > = Engine::builder()
        .started(RunSequence::new().start_run("frozen declared configuration"))
        .problem(declared)
        .proposer(proposer)
        .observers(Observers::new(
            DestroySchedule::fixed(size),
            constraint_solver_lns::NoopRecorder,
        ))
        .initial(initial)
        .budget(IterationBudget::iterations(NonZeroU64::MIN))
        .phase_work_budget(phase_work_budget)
        .rng(DeterministicRng::new(0).fork("search"))
        .stopping(stopping)
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal();
}

#[expect(
    clippy::type_complexity,
    reason = "exact function pointer types assert the public signatures"
)]
pub(super) fn frozen_declared_layer() {
    fn selector_contract(_selector: impl SelectFreed<FrozenConflictProblem>) {}
    fn related_selector_contract(_selector: impl SelectFreed<FrozenRelatedProblem>) {}
    fn repair_selection_contract<'menu>(
        repair: &FrozenRepair,
        context: constraint_solver_lns::SelectionContext<'menu, '_, FrozenProblem>,
        workspace: &mut (),
    ) -> RepairSelection<'menu, FrozenProblem> {
        <FrozenRepair as Repair<FrozenProblem>>::select(repair, context, workspace)
    }

    let size = DestroySize::new(NonZeroUsize::MIN);

    freeze_scored_surface();

    let _: for<'run, 'menu> fn(
        &mut FrozenProposer,
        ProposalContext<'run, FrozenProblem, ()>,
        ProposalMenu<'menu, FrozenProblem>,
    ) -> ProposalData<'menu, FrozenProblem> = <FrozenProposer as Propose<FrozenProblem>>::propose;
    let _: fn(
        &FrozenRepair,
        constraint_solver_lns::RepairContext<'_, FrozenProblem>,
        &mut (),
    ) -> RepairResult<FrozenProblem> = <FrozenRepair as Repair<FrozenProblem>>::repair;
    let _: for<'domain> fn(
        &FrozenSelector,
        &FrozenConflictProblem,
        &EvaluatedState<FrozenConflictProblem>,
        LegalVariables<'domain>,
        DestroySize,
        &mut DeterministicRng,
        &mut (),
        &mut Vec<VariableId>,
    ) = <FrozenSelector as SelectFreed<FrozenConflictProblem>>::select;

    let _: fn(&FrozenRepair) -> () = <FrozenRepair as Repair<FrozenProblem>>::new_workspace;
    let _: fn(&FrozenSelector) -> () =
        <FrozenSelector as SelectFreed<FrozenConflictProblem>>::new_workspace;

    let _: LnsProposer<FrozenRepair, ()> = LnsProposer::new(FrozenRepair, ());
    let _: MinConflictsWorkspace<(), u8> = MinConflictsWorkspace::default();
    let _: ConflictWalkWorkspace = ConflictWalkWorkspace::default();
    let _: IncidenceWeightedWorkspace = IncidenceWeightedWorkspace::default();
    let _: constraint_solver_lns::RelatedWalkWorkspace =
        constraint_solver_lns::RelatedWalkWorkspace::default();
    let _: WeightedSamplingWorkspace = WeightedSamplingWorkspace::default();

    freeze_declared_engine(size);

    let _: MinConflictsRepair<RandomK> = MinConflictsRepair::new(RandomK);
    let _: MinConflictsRepair<RandomK> =
        MinConflictsRepair::new(RandomK).metered(constraint_solver_lns::ProbeMeter::new());
    let _: MinConflictsRepair<FrozenSelector> = MinConflictsRepair::new(FrozenSelector);
    selector_contract(IncidenceWeighted::with_floor(NonZeroU64::MIN));
    selector_contract(ConflictWalk);
    related_selector_contract(constraint_solver_lns::RelatedWalk);
    let _: IncidenceWeighted = IncidenceWeighted::random_k_corner();
    let _: IncidenceWeighted = IncidenceWeighted::conflicted_k_corner();

    let mut relationships = Vec::new();
    FrozenConflictProblem.related(VariableId(0), &mut relationships);

    let problem = FrozenProblem::new();
    let setup = RunSetupEvaluation::evaluate(&problem, 1);
    let current = setup.evaluated();
    let mut rng = DeterministicRng::new(0);
    let mut selection_workspace = VariableSelectionWorkspace::new(());
    let _: usize = with_selected_variables(
        &problem,
        current,
        &RandomK,
        size,
        &mut selection_workspace,
        &mut rng,
        |selected: SelectedVariables<'_, FrozenProblem>, _rng| {
            let _: &EvaluatedState<FrozenProblem> = selected.current();
            let _: bool = selected.is_empty();
            let _: Vec<VariableId> = selected.ids().collect();
            let _: Vec<usize> = selected.slots().collect();
            selected.len()
        },
    );
}
