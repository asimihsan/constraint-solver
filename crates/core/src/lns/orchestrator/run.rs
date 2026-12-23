// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Main deterministic LNS execution loop and its named internal authorities.

use crate::{StopReason, repair::RepairBatchBackend};

use super::super::{
    LnsLifecycleObserver, LnsOptions, LnsReport, NeighborhoodFeedback,
    application::record_completed_iteration,
    archive::LnsArchiveState,
    candidate::CandidateScores,
    exploration::LnsExplorationState,
    exploration_phase::{PhaseInputs, phase_instance_ordinal, run_exploration_phase},
    final_report::{BestStateSnapshot, FinishedLns, finish_report},
    memory::LnsMemoryState,
    outcome::IterationContext,
    score_state::{LnsScoreRole, validate_lns_score},
};
use super::{
    LnsRunError, RunAuthorities, predecision, run_iteration,
    selection::{
        BarrenPhase, PhaseExit, improved_best_score, phase_exit_for_decision, target_reached,
    },
    with_selector_identity,
};

use super::LnsProblem;

#[expect(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "top-level orchestration keeps lifecycle and objective authority ordering explicit"
)]
pub(in crate::lns) fn run_lns_with_optional_context<P, S, B, O>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    mut options: LnsOptions,
    observer: &mut O,
    authorities: RunAuthorities<'_, '_, '_, '_, '_, '_, '_, P>,
) -> Result<LnsReport, LnsRunError>
where
    P: LnsProblem,
    S: super::super::DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
    O: LnsLifecycleObserver,
{
    let RunAuthorities {
        has_decision_context,
        objective: objective_authority,
        pre_lns: mut pre_lns_runtime,
        refinement: mut refinement_runtime,
        predecision: mut predecision_runtime,
        phase_root: mut phase_root_runtime,
    } = authorities;
    if options.pre_lns_operators.has_enabled_entries() {
        if pre_lns_runtime.is_none() {
            return Err(LnsRunError::OperatorRegistryRequired {
                lifecycle: crate::OperatorLifecycleKind::PreLns,
            });
        }
    } else {
        // A schedule with no enabled entries must stay an exact behavioral
        // identity with the plain front doors, including reported evidence.
        pre_lns_runtime = None;
    }
    if options.proposal_refiners.has_enabled_entries() && refinement_runtime.is_none() {
        return Err(LnsRunError::OperatorRegistryRequired {
            lifecycle: crate::OperatorLifecycleKind::Refinement,
        });
    }
    if !has_decision_context
        && (options.pre_lns_operators.has_enabled_entries()
            || options.proposal_refiners.has_enabled_entries())
    {
        return Err(LnsRunError::DecisionContextRequired);
    }
    let initial_score = objective_authority.capture_run_start(problem)?.score;
    validate_lns_score(&initial_score, LnsScoreRole::Initial, None)?;
    let initial_fingerprint = observer
        .wants_lifecycle_events()
        .then(|| problem.state_fingerprint())
        .flatten();
    observer.on_search_run_started(&initial_score, initial_fingerprint.as_ref());
    let seed_score = if let Some(runtime) = pre_lns_runtime.as_deref_mut() {
        super::super::pre_lns::execute_pre_lns(
            problem,
            runtime,
            objective_authority,
            observer,
            initial_score.clone(),
        )?
    } else {
        initial_score.clone()
    };
    let mut current_origin = match pre_lns_runtime.as_deref() {
        Some(runtime) => runtime.current_state_origin()?,
        None => crate::LnsReturnedStateOrigin::RunStart,
    };
    validate_lns_score(
        &seed_score,
        LnsScoreRole::Current,
        Some(initial_score.score.schema().identity()),
    )?;
    if let Some(target_score) = options.target_score.as_ref() {
        validate_lns_score(
            target_score,
            LnsScoreRole::Target,
            Some(seed_score.score.schema().identity()),
        )?;
    }
    let mut current_score = seed_score.clone();
    let mut best_score = current_score.clone();
    validate_lns_score(
        &current_score,
        LnsScoreRole::Current,
        Some(seed_score.score.schema().identity()),
    )?;
    validate_lns_score(
        &best_score,
        LnsScoreRole::Best,
        Some(seed_score.score.schema().identity()),
    )?;
    let mut acceptance = options.acceptance.state(&seed_score)?;
    let mut best_state = BestStateSnapshot::new(
        problem,
        options.final_state_policy,
        objective_authority.best_pair(),
        current_origin.clone(),
    );
    let mut archive = LnsArchiveState::new(problem, options.archive.clone(), options.budget.seed);
    let mut memory = LnsMemoryState::new(std::mem::take(&mut options.memory));
    let mut exploration = LnsExplorationState::new(options.exploration.clone());
    if memory.detects_repeats()
        && let Some(fingerprint) = problem.state_fingerprint()
    {
        memory.remember_seed(fingerprint);
    }
    let mut accepted_count: u64 = 0;
    let mut rejected_count: u64 = 0;
    let mut iterations = Vec::new();
    let mut exploration_phases = Vec::new();
    let mut terminal_selector_ineligible_iteration = None;
    let iteration_bound = options.budget.effective_iteration_bound();
    let mut stop_reason = StopReason::IterationLimit;
    let mut prior_accepted_before_residue = None;
    let backend_capabilities = backend.batch_capabilities();
    for iteration in 0..iteration_bound {
        if target_reached(&current_score, &options) {
            stop_reason = StopReason::TargetScoreReached;
            break;
        }
        if memory.filters_tabu() {
            memory.expire_tabu(iteration);
        }

        if let Some(request) = exploration.portfolio_sweep_request(iteration) {
            let best_before_phase = best_score.score.values().to_vec();
            let phase_root_runtime_for_phase = phase_root_runtime.as_deref_mut();
            let phase = run_exploration_phase(
                problem,
                selector,
                backend,
                PhaseInputs {
                    request,
                    phase_instance_ordinal: phase_instance_ordinal(exploration_phases.len())?,
                    iteration,
                    seed: options.budget.seed,
                    backend_name: backend.batch_backend_name(),
                    backend_capabilities: backend_capabilities.clone(),
                    current_score: &current_score,
                    best_score: &best_score,
                    acceptance: &acceptance,
                    memory: &memory,
                },
                observer,
                has_decision_context,
                objective_authority,
                refinement_runtime.as_deref_mut(),
                phase_root_runtime_for_phase,
            )?;
            super::state_origin::verify_exploration_recovery(problem, &phase.report)?;
            let phase_decision = phase.report.decision;
            exploration_phases.push(phase.report);
            match phase.commit {
                None => {
                    let Ok(barren) = BarrenPhase::try_from(phase_decision) else {
                        stop_reason = StopReason::BackendUnavailable;
                        break;
                    };
                    match phase_exit_for_decision(barren) {
                        PhaseExit::EndRun(reason) => {
                            stop_reason = reason;
                            break;
                        }
                        // Fall through: a barren phase completes no iteration.
                        PhaseExit::EndPhase => {}
                    }
                }
                Some(commit) => {
                    current_score = commit.current_score;
                    best_score = commit.best_score;
                    validate_lns_score(
                        &current_score,
                        LnsScoreRole::Current,
                        Some(seed_score.score.schema().identity()),
                    )?;
                    validate_lns_score(
                        &best_score,
                        LnsScoreRole::Best,
                        Some(seed_score.score.schema().identity()),
                    )?;
                    acceptance = commit.acceptance;
                    memory = commit.memory;
                    accepted_count = accepted_count.saturating_add(commit.accepted_count_delta);
                    rejected_count = rejected_count.saturating_add(commit.rejected_count_delta);
                    let mut report = commit.report;
                    current_origin = crate::LnsReturnedStateOrigin::Proposal {
                        occurrence: commit.selected_occurrence,
                    };
                    let improved_phase_best =
                        best_score.score.values() < best_before_phase.as_slice();
                    if improved_phase_best {
                        let best_state_origin = commit
                            .best_origin
                            .as_ref()
                            .map(crate::LnsReturnedStateOrigin::proposal)
                            .ok_or(LnsRunError::MissingStateOrigin {
                                transition: crate::LnsStateOriginTransition::ExplorationCommit,
                            })?;
                        best_state.record_snapshot(
                            commit.best_snapshot.clone(),
                            commit.best_origin.clone(),
                            best_state_origin,
                            objective_authority.best_pair(),
                        );
                    }
                    let archive_result = archive.after_iteration(
                        problem,
                        &report,
                        improved_phase_best,
                        &mut current_score,
                        observer,
                        objective_authority,
                    )?;
                    report.archive_events = archive_result.events;
                    if let Some(prior_accepted) = archive_result.prior_accepted_before_residue {
                        current_origin =
                            crate::LnsReturnedStateOrigin::UnverifiedArchiveRecovery { iteration };
                        prior_accepted_before_residue = Some(prior_accepted);
                        stop_reason = StopReason::BackendUnavailable;
                    } else {
                        if let Some(restored) =
                            super::state_origin::restored(&report.archive_events)?
                        {
                            current_origin = restored;
                        }
                        acceptance.synchronize_current(&current_score)?;
                    }
                    let feedback = NeighborhoodFeedback::from_iteration(
                        &report,
                        commit.feedback_outcome.clone(),
                        options.budget.max_iterations,
                    );
                    exploration.complete_iteration(feedback.archive_restored_state());
                    selector.feedback(&feedback);
                    record_completed_iteration(
                        problem,
                        &mut iterations,
                        report,
                        &current_score,
                        &current_origin,
                    );
                    if stop_reason == StopReason::IterationLimit
                        && let Some(terminal_reason) = commit.stop_reason
                    {
                        stop_reason = terminal_reason;
                    }
                    if stop_reason != StopReason::IterationLimit {
                        break;
                    }
                    if target_reached(&current_score, &options) {
                        stop_reason = StopReason::TargetScoreReached;
                        break;
                    }
                    continue;
                }
            }
        }

        let (selected_neighborhood_result, pending_operator_visit) = if has_decision_context {
            let result = if let Some(runtime) = predecision_runtime.as_deref_mut() {
                predecision::select_ordinary(
                    problem,
                    selector,
                    iteration,
                    options.budget.seed,
                    observer,
                    runtime,
                )?
            } else {
                selector.select_with_decision_evidence(problem, iteration, options.budget.seed)?
            };
            result.validate()?;
            let selected_visit_ids = observer.on_operator_selection_transcript(
                iteration,
                crate::LnsDecisionExecutionContext::Ordinary,
                None,
                None,
                0,
                &result.transcript,
            );
            if selected_visit_ids.len() != usize::from(result.neighborhood.is_some()) {
                return Err(
                    crate::OperatorSelectionTranscriptError::InvalidDecisionEvidence.into(),
                );
            }
            (result.neighborhood, selected_visit_ids.into_iter().next())
        } else {
            (
                selector.select(problem, iteration, options.budget.seed),
                None,
            )
        };
        let Some(selected_neighborhood) = selected_neighborhood_result else {
            if !has_decision_context {
                observer.on_preproposal_decision(
                    iteration,
                    crate::LnsDecisionExecutionContext::Ordinary,
                    None,
                    None,
                    0,
                    crate::LnsStepDecisionOutcome::Ineligible,
                );
            }
            terminal_selector_ineligible_iteration = Some(iteration);
            stop_reason = StopReason::NoAcceptedMove;
            break;
        };
        let neighborhood = with_selector_identity(selected_neighborhood, selector.selector_id());
        let finalized_repair_pool_maximum = selector.selected_repair_pool_bound(&neighborhood);

        let best_before_iteration = best_score.score.values().to_vec();
        let mut outcome = run_iteration(
            problem,
            backend,
            IterationContext::new(
                iteration,
                neighborhood,
                backend.batch_backend_name().to_owned(),
                current_score.clone(),
                backend_capabilities.clone(),
            )
            .with_pending_operator_visit(pending_operator_visit)
            .with_finalized_repair_pool_maximum(finalized_repair_pool_maximum),
            CandidateScores {
                current: &mut current_score,
                best: &mut best_score,
                acceptance: &mut acceptance,
                memory: &mut memory,
                accepted_count: &mut accepted_count,
                rejected_count: &mut rejected_count,
                acceptance_thresholds: None,
            },
            observer,
            objective_authority,
            refinement_runtime.as_deref_mut(),
            predecision_runtime.as_deref_mut(),
        )?;

        outcome.explain_failure(problem);
        if !has_decision_context && let Some(status) = outcome.preproposal_status() {
            observer.on_preproposal_decision(
                outcome.report().iteration,
                crate::LnsDecisionExecutionContext::Ordinary,
                None,
                None,
                0,
                crate::LnsStepDecisionOutcome::NoProposal(status.clone()),
            );
        }
        if let Some(terminal_reason) = outcome.stop_reason() {
            stop_reason = terminal_reason;
        }
        let best_improved =
            improved_best_score(outcome.report(), &best_score, best_before_iteration);
        let committed = outcome.committed_occurrence();
        let accepted = committed.is_some();
        if let Some(occurrence) = committed {
            current_origin = crate::LnsReturnedStateOrigin::Proposal {
                occurrence: occurrence.clone(),
            };
        }
        if best_improved {
            let best_state_origin = outcome
                .report()
                .best_promotion_origin
                .as_ref()
                .map(crate::LnsReturnedStateOrigin::proposal)
                .ok_or(LnsRunError::MissingStateOrigin {
                    transition: crate::LnsStateOriginTransition::AcceptedProposal,
                })?;
            best_state.record(
                problem,
                outcome.report().best_promotion_origin.clone(),
                best_state_origin,
                objective_authority.best_pair(),
            );
        }
        validate_lns_score(
            &current_score,
            LnsScoreRole::Current,
            Some(seed_score.score.schema().identity()),
        )?;
        validate_lns_score(
            &best_score,
            LnsScoreRole::Best,
            Some(seed_score.score.schema().identity()),
        )?;
        let feedback_outcome = outcome.feedback_outcome().clone();
        let mut report = outcome.into_report();
        let archive_result = archive.after_iteration(
            problem,
            &report,
            best_improved,
            &mut current_score,
            observer,
            objective_authority,
        )?;
        report.archive_events = archive_result.events;
        if let Some(prior_accepted) = archive_result.prior_accepted_before_residue {
            current_origin = crate::LnsReturnedStateOrigin::UnverifiedArchiveRecovery { iteration };
            prior_accepted_before_residue = Some(prior_accepted);
            stop_reason = StopReason::BackendUnavailable;
        } else {
            if let Some(restored) = super::state_origin::restored(&report.archive_events)? {
                current_origin = restored;
            }
            acceptance.synchronize_current(&current_score)?;
        }
        let feedback = NeighborhoodFeedback::from_iteration(
            &report,
            feedback_outcome,
            options.budget.max_iterations,
        );
        exploration.complete_iteration(feedback.archive_restored_state());
        selector.feedback(&feedback);
        record_completed_iteration(
            problem,
            &mut iterations,
            report,
            &current_score,
            &current_origin,
        );

        if stop_reason != StopReason::IterationLimit {
            break;
        }
        if accepted && target_reached(&current_score, &options) {
            stop_reason = StopReason::TargetScoreReached;
            break;
        }
    }

    let mut report = finish_report(
        problem,
        options,
        FinishedLns {
            seed_score,
            current_score,
            current_origin,
            prior_accepted_before_residue,
            best_score,
            best_state,
            archive,
            accepted_count,
            rejected_count,
            stop_reason,
            iterations,
            exploration_phases,
            terminal_selector_ineligible_iteration,
        },
        observer,
        objective_authority,
    )?;
    if let Some(runtime) = pre_lns_runtime {
        report.pre_lns_selections = runtime.take_records();
        report.pre_lns_resources = Some(runtime.finish_resources(&report.pre_lns_selections)?);
    }
    let returned_fingerprint = observer
        .wants_lifecycle_events()
        .then(|| problem.state_fingerprint())
        .flatten();
    observer.on_search_run_finished(&report, returned_fingerprint.as_ref());
    Ok(report)
}
