// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Isolated one-transaction execution of the frozen scheduling probe.

use std::collections::BTreeMap;
use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_example_lns_employee_scheduling::{
    FamilySplit, Instance, InstanceFamily, ScheduleQuality, Shift, check_schedule, schedule_problem,
};
use constraint_solver_lns::{
    AcceptancePolicy, CountedWork, CspProblem, DeclaredEvaluationAllowance,
    DeclaredValidationAllowance, DeclaredWorkSpec, DestroySchedule, DestroySize, DeterministicRng,
    Engine, Evaluation as _, IterationBudget, LifecycleEvent, LnsProposer, Observers,
    PhaseWorkBudget, PhaseWorkBudgetComponents, PhaseWorkRemaining, Problem as _,
    RecordingRecorder, RunSequence, RunSetupEvaluation, ScoredMinConflictsRepair, StoppingRule,
    TerminalCause, TransactionOutcome, VariableId,
};
use serde::{Deserialize, Serialize};

use super::analysis::analyze;
use super::menu::{CandidateSet, candidate_sets};
use super::protocol::{GroupSpec, HeadroomProtocol, probe_family_spec};
use super::scorer::FixedSetScorer;
use super::types::{
    AnalysisReport, CheckerEvidence, EngineOutcome, TerminalKind, TrialKey, TrialRow, TrialSplit,
    WorkEvidence,
};

/// Complete retained evidence and priority-ordered disposition.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct HeadroomStudyReport {
    /// Checked protocol version.
    pub protocol_version: String,
    /// All selection and untouched confirmation rows.
    pub rows: Vec<TrialRow>,
    /// Deterministic paired analysis.
    pub analysis: AnalysisReport,
}

/// A checked runner input or lifecycle boundary failed.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum RunnerError {
    /// Generated family construction failed.
    #[error("generated scheduling family is invalid: {0}")]
    Family(String),
    /// Protocol and generated family disagree.
    #[error("scheduling group {group} is invalid: {detail}")]
    Group {
        /// Readable group identity.
        group: String,
        /// Failed structural boundary.
        detail: String,
    },
}

/// Runs every frozen counterfactual with an immediate identical replay.
pub fn run_headroom_probe(protocol: &HeadroomProtocol) -> Result<HeadroomStudyReport, RunnerError> {
    let family = probe_family()?;
    let mut rows = Vec::with_capacity(protocol.expected_rows());
    for (group_index, group) in protocol.groups().iter().enumerate() {
        let generated = family.generate(
            FamilySplit::Training,
            group.family_lineage,
            group.family_size,
        );
        let instance = &generated.instance;
        let expected_domain = instance
            .employees
            .len()
            .saturating_mul(usize::try_from(instance.days).unwrap_or(usize::MAX));
        if expected_domain != group.legal_domain_size {
            return Err(group_error(
                group,
                "legal-domain size differs from generated instance",
            ));
        }
        let root = root_for_group(instance, group, group_index)?;
        let sets = candidate_sets(instance, group, &root)
            .ok_or_else(|| group_error(group, "candidate menu could not realize sixteen sets"))?;
        for set in &sets {
            for stream in protocol.selection_streams() {
                rows.push(run_checked_trial(
                    instance,
                    group,
                    set,
                    TrialSplit::Selection,
                    stream,
                    &root,
                )?);
            }
            for stream in protocol.confirmation_streams() {
                rows.push(run_checked_trial(
                    instance,
                    group,
                    set,
                    TrialSplit::Confirmation,
                    stream,
                    &root,
                )?);
            }
        }
    }
    assign_selection_ranks(&mut rows);
    let analysis = analyze(protocol, &rows);
    Ok(HeadroomStudyReport {
        protocol_version: protocol.version().to_owned(),
        rows,
        analysis,
    })
}

fn probe_family() -> Result<InstanceFamily, RunnerError> {
    InstanceFamily::new(probe_family_spec(), 212_000)
        .map_err(|cause| RunnerError::Family(cause.to_string()))
}

fn root_for_group(
    instance: &Instance,
    group: &GroupSpec,
    group_index: usize,
) -> Result<Vec<Shift>, RunnerError> {
    let problem = schedule_problem(instance);
    let mut rng = DeterministicRng::with_stream(
        212_100_u64.saturating_add(u64::try_from(group_index).unwrap_or(u64::MAX)),
        group.root.as_str(),
    );
    for _ in 0_u8..64_u8 {
        let root = problem.random_assignment(&mut rng);
        let evaluated = RunSetupEvaluation::evaluate(&problem, root.clone())
            .into_parts()
            .0;
        if !evaluated.evaluation().score().is_feasible() {
            return Ok(root);
        }
    }
    Err(group_error(
        group,
        "could not generate an infeasible readable root",
    ))
}

fn run_checked_trial(
    instance: &Instance,
    group: &GroupSpec,
    set: &CandidateSet,
    split: TrialSplit,
    stream: &super::types::StreamSpec,
    root: &[Shift],
) -> Result<TrialRow, RunnerError> {
    let first = run_trial(instance, group, set, split, stream, root)?;
    let replay = run_trial(instance, group, set, split, stream, root)?;
    let mut retained = first;
    retained.replay_confirmed = retained == replay;
    Ok(retained)
}

#[expect(
    clippy::too_many_lines,
    reason = "one transaction keeps engine, checker, work, and replay evidence aligned"
)]
fn run_trial(
    instance: &Instance,
    group: &GroupSpec,
    set: &CandidateSet,
    split: TrialSplit,
    stream: &super::types::StreamSpec,
    root: &[Shift],
) -> Result<TrialRow, RunnerError> {
    let root_before = root.to_vec();
    let problem = schedule_problem(instance);
    let destroy = DestroySize::new(
        NonZeroUsize::new(group.exact_k).ok_or_else(|| group_error(group, "exact k is zero"))?,
    );
    let repair = ScoredMinConflictsRepair::new(FixedSetScorer::ready(
        set.members().iter().copied().map(VariableId).collect(),
    ));
    let workspace = <ScoredMinConflictsRepair<FixedSetScorer> as constraint_solver_lns::Repair<
        CspProblem<Shift, ScheduleQuality>,
    >>::new_workspace(&repair);
    let proposer = LnsProposer::new(repair, workspace);
    let decisions = u64::try_from(problem.inventory().domains.len()).unwrap_or(u64::MAX);
    let constraints =
        u64::try_from(problem.inventory().constraint_scopes.len()).unwrap_or(u64::MAX);
    let phase_budget =
        PhaseWorkBudget::<DeclaredWorkSpec>::from_components(PhaseWorkBudgetComponents {
            selection: CountedWork(100_000),
            realization: CountedWork(100_000),
            repair_construction: CountedWork(100_000),
            backend: CountedWork(100_000),
            materialization: CountedWork(100_000),
            evaluation: DeclaredEvaluationAllowance {
                evaluations: 1,
                constraint_tests: constraints,
                soft_objective_evaluations: 1,
            },
            validation: DeclaredValidationAllowance {
                validations: 1,
                decisions,
                constraint_tests: constraints,
                soft_objective_evaluations: 1,
                evaluation_comparisons: 1,
            },
        });
    let initial_work = phase_budget.remaining();
    let configuration = TrialKey {
        group: group.key(),
        set: set.id().clone(),
        split,
        stream: stream.label.clone(),
    };
    let report = Engine::builder()
        .started(RunSequence::new().start_run(configuration.clone()))
        .problem(problem)
        .proposer(proposer)
        .observers(Observers::new(
            DestroySchedule::fixed(destroy),
            RecordingRecorder::default(),
        ))
        .initial(root.to_vec())
        .budget(IterationBudget::iterations(NonZeroU64::MIN))
        .phase_work_budget(phase_budget)
        .rng(DeterministicRng::with_stream(
            stream.seed,
            stream.label.as_str(),
        ))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal();
    let contract_violation = matches!(&report.cause, TerminalCause::ContractViolation(_));
    let mut candidate = None;
    let mut canonical_repair_order = false;
    for event in report.recorder().events() {
        if let LifecycleEvent::Transaction(transaction) = event
            && let TransactionOutcome::Decided(decided) = &transaction.outcome
        {
            candidate = Some((
                decided.candidate_state.key.clone(),
                decided.evaluation.clone(),
            ));
            let realized: Vec<_> = decided
                .candidate_facts
                .relations()
                .realized()
                .iter()
                .map(|variable| variable.0)
                .collect();
            canonical_repair_order = realized == set.members();
        }
    }
    let (candidate_state, evaluation) = if contract_violation {
        (
            report.current.state().clone(),
            report.current.evaluation().clone(),
        )
    } else {
        candidate.ok_or_else(|| group_error(group, "engine produced no decided candidate"))?
    };
    let check = check_schedule(instance, &candidate_state);
    let engine_objective = objective(*evaluation.score().quality());
    let violations = u64::from(evaluation.score().violations().get());
    let checked_objective = objective(check.quality);
    let checker_violations = u64::try_from(check.failures.len()).unwrap_or(u64::MAX);
    let feasible = violations == 0;
    Ok(TrialRow {
        key: configuration,
        root: group.root.clone(),
        exact_k: group.exact_k,
        set_role: set.role(),
        selection_rank: None,
        canonical_members: set.members().to_vec(),
        engine: EngineOutcome {
            feasible,
            objective: engine_objective,
            violations,
            iterations: report.iterations,
            terminal: if contract_violation {
                TerminalKind::ContractViolation
            } else if feasible {
                TerminalKind::Feasible
            } else {
                TerminalKind::BudgetExhausted
            },
        },
        checker: CheckerEvidence {
            feasible: check.feasible,
            objective: checked_objective,
            violations: checker_violations,
            complete: candidate_state.len() == root.len(),
            agrees_with_engine: check.feasible == feasible
                && checked_objective == engine_objective
                && checker_violations == violations,
        },
        work: used_work(&initial_work, &report.phase_work_remaining),
        rng: report.rng,
        replay_confirmed: false,
        root_unchanged: root == root_before.as_slice(),
        canonical_repair_order,
    })
}

fn objective(quality: ScheduleQuality) -> u64 {
    u64::from(quality.worst_overshoot)
        .saturating_mul(1_000)
        .saturating_add(u64::from(quality.preference_violations))
}

fn used_work(
    initial: &PhaseWorkRemaining<DeclaredWorkSpec>,
    remaining: &PhaseWorkRemaining<DeclaredWorkSpec>,
) -> WorkEvidence {
    let evaluation = initial.evaluation();
    let evaluation_left = remaining.evaluation();
    let validation = initial.validation();
    let validation_left = remaining.validation();
    WorkEvidence {
        selection: initial
            .selection()
            .0
            .saturating_sub(remaining.selection().0),
        realization: initial
            .realization()
            .0
            .saturating_sub(remaining.realization().0),
        repair_construction: initial
            .repair_construction()
            .0
            .saturating_sub(remaining.repair_construction().0),
        backend: initial.backend().0.saturating_sub(remaining.backend().0),
        materialization: initial
            .materialization()
            .0
            .saturating_sub(remaining.materialization().0),
        evaluation: evaluation
            .evaluations
            .saturating_sub(evaluation_left.evaluations)
            .saturating_add(
                evaluation
                    .constraint_tests
                    .saturating_sub(evaluation_left.constraint_tests),
            )
            .saturating_add(
                evaluation
                    .soft_objective_evaluations
                    .saturating_sub(evaluation_left.soft_objective_evaluations),
            ),
        validation: validation
            .validations
            .saturating_sub(validation_left.validations)
            .saturating_add(
                validation
                    .decisions
                    .saturating_sub(validation_left.decisions),
            )
            .saturating_add(
                validation
                    .constraint_tests
                    .saturating_sub(validation_left.constraint_tests),
            )
            .saturating_add(
                validation
                    .soft_objective_evaluations
                    .saturating_sub(validation_left.soft_objective_evaluations),
            )
            .saturating_add(
                validation
                    .evaluation_comparisons
                    .saturating_sub(validation_left.evaluation_comparisons),
            ),
    }
}

fn assign_selection_ranks(rows: &mut [TrialRow]) {
    let mut grouped: BTreeMap<_, BTreeMap<_, SelectionLoss>> = BTreeMap::new();
    for row in rows
        .iter()
        .filter(|row| row.key.split == TrialSplit::Selection)
    {
        let loss = grouped
            .entry(row.key.group.clone())
            .or_default()
            .entry(row.key.set.clone())
            .or_default();
        loss.violations = loss
            .violations
            .saturating_add(u128::from(row.checker.violations));
        loss.objective = loss
            .objective
            .saturating_add(u128::from(row.checker.objective));
    }
    let mut ranks = BTreeMap::new();
    for (group, losses) in grouped {
        let mut ordered: Vec<_> = losses.into_iter().collect();
        ordered.sort_by_key(|(set, loss)| (*loss, set.clone()));
        for (rank, (set, _)) in ordered.into_iter().enumerate() {
            ranks.insert(
                (group.clone(), set),
                u32::try_from(rank).unwrap_or(u32::MAX),
            );
        }
    }
    for row in rows
        .iter_mut()
        .filter(|row| row.key.split == TrialSplit::Selection)
    {
        row.selection_rank = ranks
            .get(&(row.key.group.clone(), row.key.set.clone()))
            .copied();
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
struct SelectionLoss {
    violations: u128,
    objective: u128,
}

fn group_error(group: &GroupSpec, detail: &str) -> RunnerError {
    RunnerError::Group {
        group: group.group.to_string(),
        detail: detail.to_owned(),
    }
}

#[cfg(test)]
#[path = "runner_tests.rs"]
mod tests;
