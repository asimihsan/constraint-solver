// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Runtime resolution for the declared configuration tree.

use std::num::NonZeroU64;

use constraint_solver_lns::{
    AcceptancePolicy, Advance, CspProblem, DeclaredRecorder, DeclaredWorkSpec, DeterministicRng,
    Engine, EvaluatedState, IterationBudget, IterationGrant, LnsProposer, MinConflictsRepair,
    MinConflictsWorkspace, NoQuality, Observers, PhaseWorkBudget, PhaseWorkRemaining, Repair,
    RepairContext, RepairResult, RepairSelection, ReproducibleRng as _, RetentionPolicy,
    RunSequence, SelectionContext, StoppingRule, TerminalResult,
};

use crate::freed::{ConfiguredSelection, ConfiguredSelectionWorkspace};
use crate::{FreedConfig, InvalidDestroyConfig, SearchConfig, TerminationConfig};

/// Configuration after problem-dependent values have been resolved.
///
/// The iteration horizon, destroy schedule, freed policy, acceptance policy,
/// stagnation limit, and seven-phase work budget are all explicit.  In
/// particular, [`SearchConfig::phase_work`] is carried unchanged; it is never
/// reconstructed from the iteration horizon or the problem inventory.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedDeclaredRunConfig {
    /// The run's iteration horizon.
    pub budget_iterations: NonZeroU64,
    /// The destroy schedule resolved against the declared variable count.
    pub destroy: constraint_solver_lns::DestroySchedule,
    /// The configured freed-variable policy.
    pub freed: FreedConfig,
    /// The independent seven-phase work budget.
    pub phase_work: PhaseWorkBudget<DeclaredWorkSpec>,
    /// The resolved acceptance policy.
    pub acceptance: AcceptancePolicy,
    /// Explicit ordinary terminal horizon.
    pub termination: TerminationConfig,
    /// Optional stagnation stop limit.
    pub stagnation: Option<NonZeroU64>,
    /// Evidence retention selected for this run.
    pub retention: RetentionPolicy,
}

impl SearchConfig {
    /// Resolves this configuration against a declared problem inventory.
    ///
    /// Only the fractional destroy schedule needs problem-dependent input.
    /// All seven phase allowances are copied from the configuration without
    /// scaling, inference, or cross-routing.
    pub fn resolve<V: Copy + Eq, Q: Copy + Ord>(
        &self,
        problem: &CspProblem<V, Q>,
    ) -> Result<ResolvedDeclaredRunConfig, InvalidDestroyConfig> {
        self.resolve_with_retention(problem, RetentionPolicy::Summary)
    }

    /// Resolves this configuration with an explicit evidence-retention choice.
    pub fn resolve_with_retention<V: Copy + Eq, Q: Copy + Ord>(
        &self,
        problem: &CspProblem<V, Q>,
        retention: RetentionPolicy,
    ) -> Result<ResolvedDeclaredRunConfig, InvalidDestroyConfig> {
        let variable_count = usize::try_from(problem.variable_count()).unwrap_or(usize::MAX);
        Ok(ResolvedDeclaredRunConfig {
            budget_iterations: self.budget_iterations,
            destroy: self.destroy.to_schedule(variable_count)?,
            freed: self.freed,
            phase_work: self.phase_work.to_budget(),
            acceptance: self.acceptance.to_policy(),
            termination: self.termination,
            stagnation: self.stagnation,
            retention,
        })
    }
}

/// Complete owned result of a declared min-conflicts run.
pub type DeclaredTerminalResult<V, Q = NoQuality> = TerminalResult<
    ResolvedDeclaredRunConfig,
    CspProblem<V, Q>,
    constraint_solver_lns::DestroySchedule,
    DeclaredRecorder<ResolvedDeclaredRunConfig, CspProblem<V, Q>>,
>;

type DeclaredEngine<V, Q> = Engine<
    ResolvedDeclaredRunConfig,
    CspProblem<V, Q>,
    LnsProposer<
        BoxedWorkspaceRepair<MinConflictsRepair<ConfiguredSelection>>,
        Box<MinConflictsWorkspace<ConfiguredSelectionWorkspace, V>>,
    >,
    constraint_solver_lns::DestroySchedule,
    DeclaredRecorder<ResolvedDeclaredRunConfig, CspProblem<V, Q>>,
>;

/// Keeps the common facade compact with one run-long scratch allocation.
struct BoxedWorkspaceRepair<R>(R);

impl<P, R> Repair<P> for BoxedWorkspaceRepair<R>
where
    P: constraint_solver_lns::Problem,
    R: Repair<P>,
{
    type Workspace = Box<R::Workspace>;

    fn new_workspace(&self) -> Self::Workspace {
        Box::new(self.0.new_workspace())
    }

    fn select<'menu>(
        &self,
        context: SelectionContext<'menu, '_, P>,
        workspace: &mut Self::Workspace,
    ) -> RepairSelection<'menu, P>
    where
        P::ActionEvidence: 'menu,
    {
        self.0.select(context, workspace.as_mut())
    }

    fn repair(
        &self,
        context: RepairContext<'_, P>,
        workspace: &mut Self::Workspace,
    ) -> RepairResult<P> {
        self.0.repair(context, workspace.as_mut())
    }
}

/// Resumable declared solve assembled by the common facade.
///
/// The concrete selector and repair dispatch stay private; callers see only
/// the stable run controls and readable engine-owned evidence.
pub struct DeclaredRun<V: Copy + Eq, Q: Copy + Ord = NoQuality> {
    engine: DeclaredEngine<V, Q>,
}

/// Result of advancing a declared run by one caller-owned grant.
pub enum DeclaredAdvance<V: Copy + Eq, Q: Copy + Ord = NoQuality> {
    /// The grant ended while the run still has work available.
    Paused(DeclaredRun<V, Q>),
    /// The run reached one typed terminal.
    Terminal(DeclaredTerminalResult<V, Q>),
}

impl<V: Copy + Eq, Q: Copy + Ord> DeclaredRun<V, Q> {
    /// Advances complete transactions until the grant ends or the run terminates.
    #[must_use]
    pub fn advance(self, grant: IterationGrant) -> DeclaredAdvance<V, Q> {
        match self.engine.advance(grant) {
            Advance::Paused(engine) => DeclaredAdvance::Paused(Self { engine }),
            Advance::Terminal(result) => DeclaredAdvance::Terminal(result),
        }
    }

    /// Runs through the remaining declared iteration horizon.
    #[must_use]
    pub fn run_to_terminal(self) -> DeclaredTerminalResult<V, Q> {
        self.engine.run_to_terminal()
    }

    /// Explicitly abandons this run while retaining its exact terminal evidence.
    #[must_use]
    pub fn finish(self) -> DeclaredTerminalResult<V, Q> {
        self.engine.finish()
    }

    /// Number of charged iterations completed so far.
    #[must_use]
    pub const fn iterations(&self) -> u64 {
        self.engine.iterations()
    }

    /// Best evaluated state retained by the engine.
    #[must_use]
    pub const fn best(&self) -> &EvaluatedState<CspProblem<V, Q>> {
        self.engine.best()
    }

    /// Exact resolved configuration recorded at run start.
    #[must_use]
    pub const fn configuration(&self) -> &ResolvedDeclaredRunConfig {
        self.engine.configuration()
    }

    /// Remaining seven-phase allowances after the last complete transaction.
    #[must_use]
    pub const fn phase_work_remaining(&self) -> &PhaseWorkRemaining<DeclaredWorkSpec> {
        self.engine.phase_work_remaining()
    }

    /// Engine-owned retention state across every pause and resume.
    #[must_use]
    pub const fn recorder(&self) -> &DeclaredRecorder<ResolvedDeclaredRunConfig, CspProblem<V, Q>> {
        self.engine.recorder()
    }
}

/// Builds a resumable declared run through the common min-conflicts facade.
///
/// The returned run-start evidence carries [`ResolvedDeclaredRunConfig`], not
/// the input document. Problem-dependent destroy resolution and the explicit
/// retention choice are therefore readable beside the seven unchanged phase
/// allowances. Advanced compositions use `constraint_solver_lns::Engine`'s
/// named builder directly.
#[bon::builder]
pub fn solve_declared<V: Copy + Eq, Q: Copy + Ord>(
    /// The configuration to run.
    config: SearchConfig,
    /// The declared problem to solve; consumed by the run.
    problem: CspProblem<V, Q>,
    /// Optional event-retention choice; defaults to constant-space summary.
    retention: Option<RetentionPolicy>,
    /// The caller-owned root generator; forwarded to the solve entry.
    rng: &DeterministicRng,
    /// Caller-owned sequence which mints a unique, contiguous run occurrence.
    runs: &mut RunSequence,
) -> Result<DeclaredRun<V, Q>, InvalidDestroyConfig> {
    let resolved = config.resolve_with_retention(&problem, retention.unwrap_or_default())?;
    let mut init_rng = rng.fork("initial-assignment");
    let initial = problem.random_assignment(&mut init_rng);
    let mut stopping = StoppingRule::none();
    if resolved.termination == TerminationConfig::FirstFeasible {
        stopping = stopping.with_feasibility_target();
    }
    if let Some(bound) = resolved.stagnation {
        stopping = stopping.with_stagnation(bound);
    }
    let repair = BoxedWorkspaceRepair(MinConflictsRepair::new(resolved.freed.to_selection()));
    let workspace = <BoxedWorkspaceRepair<MinConflictsRepair<ConfiguredSelection>> as Repair<
        CspProblem<V, Q>,
    >>::new_workspace(&repair);
    let proposer = LnsProposer::new(repair, workspace);
    let engine = Engine::builder()
        .started(runs.start_run(resolved.clone()))
        .problem(problem)
        .proposer(proposer)
        .observers(Observers::new(
            resolved.destroy.clone(),
            DeclaredRecorder::from_policy(resolved.retention),
        ))
        .initial(initial)
        .budget(IterationBudget::iterations(resolved.budget_iterations))
        .phase_work_budget(resolved.phase_work)
        .rng(rng.fork("search"))
        .stopping(stopping)
        .acceptance(resolved.acceptance)
        .build();
    Ok(DeclaredRun { engine })
}
