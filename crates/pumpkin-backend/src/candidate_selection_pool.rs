// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Ranked solution-pool support for Pumpkin candidate selection.
//!
//! Every pool slot receives a fresh translated model with all prior exact
//! assignments excluded. Canonical lexicographic fixes are permanent Pumpkin
//! constraints, so retaining a session across slots would pin the first result.

use std::num::NonZeroUsize;

use constraint_solver_core::{
    BackendEvidence, CandidateSelectionCanonicalizationState, CandidateSelectionOutcome,
    CandidateSelectionReport, CandidateSelectionResidualEvidence,
    CandidateSelectionSearchTermination, CandidateSelectionSolution, CandidateSelectionStatus,
    CandidateSelectionTerminalCause, CandidateSelectionTerminationDisposition,
    candidate_selection::backend_index::CandidateKey,
};
use pumpkin_core::termination::Instant;

use super::pool_producers::{PoolReportProducer, PoolStage, RetranslatingProducer, timed};
use super::{BACKEND_SLOT, CandidateSolveContext, PumpkinCandidateSelectionBackend};

#[path = "candidate_selection_pool/budget.rs"]
mod budget;
#[path = "candidate_selection_pool/outcome.rs"]
mod outcome;
#[path = "candidate_selection_pool/witness.rs"]
mod witness;
use budget::{pool_iteration_budget, request_scope_stop, time_limited_started_at};
use outcome::PoolOutcomeProjection;
use witness::checked_candidate_keys;

pub(in crate::candidate_selection) fn solve_context(
    context: CandidateSolveContext<'_>,
) -> CandidateSelectionOutcome {
    if context.requested_solutions() == NonZeroUsize::MIN {
        return PumpkinCandidateSelectionBackend::solve_prepared(context);
    }

    let producer = RetranslatingProducer::new(context);
    PoolSearch::new(context, producer).solve()
}

struct PoolSearch<'problem, Producer> {
    context: CandidateSolveContext<'problem>,
    started: Option<Instant>,
    excluded_assignments: Vec<Vec<CandidateKey>>,
    solutions: Vec<CandidateSelectionSolution>,
    observed_solutions: usize,
    rank_overflow: Option<constraint_solver_core::PortableRankOverflowOperands>,
    evidence: Vec<BackendEvidence>,
    producer: Producer,
}

impl<'problem, Producer: PoolReportProducer> PoolSearch<'problem, Producer> {
    fn new(context: CandidateSolveContext<'problem>, producer: Producer) -> Self {
        Self {
            context,
            started: time_limited_started_at(context.budget()),
            excluded_assignments: Vec::new(),
            solutions: Vec::new(),
            observed_solutions: 0,
            rank_overflow: None,
            evidence: Vec::new(),
            producer,
        }
    }

    fn solve(&mut self) -> CandidateSelectionOutcome {
        let mut status = CandidateSelectionStatus::Infeasible;
        let stop = loop {
            let at_capacity = self.solutions.len() == self.context.requested_solutions().get();
            let first_iteration = self.excluded_assignments.is_empty();
            let budget = self.context.budget();
            let started = self.started;
            if let Err(limit) = pool_iteration_budget(budget, started, first_iteration) {
                status = self.budget_exhausted_status();
                self.record_pre_stage_budget_exhaustion();
                break CandidateSelectionTerminationDisposition::Terminated(
                    CandidateSelectionSearchTermination::TimeBudgetExhausted { limit },
                );
            }
            let budget_after_setup =
                move || pool_iteration_budget(budget, started, first_iteration).ok();
            let stage =
                self.producer
                    .next_report(&self.excluded_assignments, budget, &budget_after_setup);
            for evidence in stage.report().evidence() {
                if !evidence.is_candidate_selection_common() && !self.evidence.contains(evidence) {
                    self.evidence.push(evidence.clone());
                }
            }
            if let PoolControl::Stop(stop) = self.accept_report(stage, at_capacity, &mut status) {
                break stop;
            }
        };

        self.finish(status, stop)
    }

    const fn budget_exhausted_status(&self) -> CandidateSelectionStatus {
        if self.solutions.is_empty() {
            CandidateSelectionStatus::Unknown
        } else {
            CandidateSelectionStatus::Feasible
        }
    }

    fn record_pre_stage_budget_exhaustion(&mut self) {
        let evidence = BackendEvidence::CandidateSelectionCanonicalization {
            backend: BACKEND_SLOT,
            state: CandidateSelectionCanonicalizationState::PrimaryIncomplete,
            completed_levels: 0,
            total_levels: self.context.index().item_count(),
            semantic_subsolves: 0,
            tie_break_subsolves: 0,
        };
        if !self.evidence.contains(&evidence) {
            self.evidence.push(evidence);
        }
    }

    fn accept_report(
        &mut self,
        stage: PoolStage,
        at_capacity: bool,
        status: &mut CandidateSelectionStatus,
    ) -> PoolControl {
        let (report, stop) = stage.into_parts();
        let stage_status = report.status();
        if !stop.supports_status(stage_status.family()) {
            self.record_terminal_cause(CandidateSelectionTerminalCause::PoolStageStatusMismatch {
                status: stage_status.family(),
                stop,
            });
            *status = CandidateSelectionStatus::Unknown;
            return PoolControl::Stop(CandidateSelectionTerminationDisposition::BackendFailed);
        }
        match stage_status {
            CandidateSelectionStatus::Optimal | CandidateSelectionStatus::Feasible => {
                self.push_solution_or_stop(&report, stop, at_capacity, status)
            }
            CandidateSelectionStatus::Infeasible => {
                *status = if self.solutions.is_empty() {
                    CandidateSelectionStatus::Infeasible
                } else {
                    CandidateSelectionStatus::Optimal
                };
                PoolControl::Stop(stop)
            }
            CandidateSelectionStatus::Unknown => {
                *status = if matches!(
                    stop,
                    CandidateSelectionTerminationDisposition::BackendFailed
                ) {
                    CandidateSelectionStatus::Unknown
                } else {
                    self.budget_exhausted_status()
                };
                PoolControl::Stop(stop)
            }
            CandidateSelectionStatus::Unsupported { .. } if !self.solutions.is_empty() => {
                *status = CandidateSelectionStatus::Unknown;
                PoolControl::Stop(CandidateSelectionTerminationDisposition::BackendFailed)
            }
            CandidateSelectionStatus::Unsupported { reason } => {
                *status = CandidateSelectionStatus::Unsupported { reason };
                PoolControl::Stop(stop)
            }
        }
    }

    fn push_solution_or_stop(
        &mut self,
        report: &CandidateSelectionReport,
        stop: CandidateSelectionTerminationDisposition,
        at_capacity: bool,
        status: &mut CandidateSelectionStatus,
    ) -> PoolControl {
        let (Some(assignment), Some(score)) = (report.assignment(), report.score()) else {
            *status = CandidateSelectionStatus::Unknown;
            self.record_terminal_cause(CandidateSelectionTerminalCause::InternalFailure {
                requested: self.context.requested_solutions().get(),
                retained: self.solutions.len(),
                observed: self.observed_solutions,
            });
            return PoolControl::Stop(CandidateSelectionTerminationDisposition::BackendFailed);
        };
        let selected = match checked_candidate_keys(self.context.index(), assignment) {
            Ok(keys) => keys,
            Err(cause) => {
                *status = CandidateSelectionStatus::Unknown;
                self.record_terminal_cause(cause);
                return PoolControl::Stop(CandidateSelectionTerminationDisposition::BackendFailed);
            }
        };
        if let Some(rank) = self
            .excluded_assignments
            .iter()
            .zip(&self.solutions)
            .find_map(|(previous, solution)| (previous == &selected).then_some(solution.rank))
        {
            *status = CandidateSelectionStatus::Unknown;
            self.record_terminal_cause(CandidateSelectionTerminalCause::RepeatedPoolAssignment {
                rank,
            });
            return PoolControl::Stop(CandidateSelectionTerminationDisposition::BackendFailed);
        }
        self.observed_solutions = self.observed_solutions.saturating_add(1);
        let report_status = report.status();
        if at_capacity {
            let pool_stop = if matches!(
                stop,
                CandidateSelectionTerminationDisposition::Terminated(
                    CandidateSelectionSearchTermination::FrontierExhausted
                        | CandidateSelectionSearchTermination::GoalSatisfied
                )
            ) {
                CandidateSelectionTerminationDisposition::Terminated(
                    CandidateSelectionSearchTermination::GoalSatisfied,
                )
            } else {
                stop
            };
            *status = report_status;
            return PoolControl::Stop(pool_stop);
        }
        let rank = match u64::try_from(self.solutions.len()) {
            Ok(rank) => rank,
            Err(_error) => {
                self.rank_overflow = Some(
                    constraint_solver_core::PortableRankOverflowOperands::from_source_index(
                        self.solutions.len(),
                        0,
                        u64::MAX,
                    ),
                );
                *status = CandidateSelectionStatus::Unknown;
                return PoolControl::Stop(CandidateSelectionTerminationDisposition::BackendFailed);
            }
        };
        self.excluded_assignments.push(selected);
        self.solutions.push(CandidateSelectionSolution {
            assignment: assignment.clone(),
            score: score.clone(),
            rank,
        });
        if matches!(report_status, CandidateSelectionStatus::Feasible) {
            *status = CandidateSelectionStatus::Feasible;
            PoolControl::Stop(stop)
        } else {
            PoolControl::Continue
        }
    }

    fn record_terminal_cause(&mut self, cause: CandidateSelectionTerminalCause) {
        self.evidence.retain(|event| {
            !matches!(
                event,
                BackendEvidence::CandidateSelectionTerminalCause { .. }
            )
        });
        self.evidence
            .push(BackendEvidence::CandidateSelectionTerminalCause {
                backend: BACKEND_SLOT,
                cause,
            });
    }

    fn finish(
        &mut self,
        mut status: CandidateSelectionStatus,
        mut stop: CandidateSelectionTerminationDisposition,
    ) -> CandidateSelectionOutcome {
        let (rank_overflow, ranking_elapsed) = timed(|| {
            self.rank_overflow
                .take()
                .or_else(|| rerank_solutions(&mut self.solutions).err())
        });
        if let Some(operands) = rank_overflow {
            self.solutions.clear();
            status = CandidateSelectionStatus::Unknown;
            stop = CandidateSelectionTerminationDisposition::BackendFailed;
            self.evidence
                .push(BackendEvidence::CandidateSelectionTerminalCause {
                    backend: BACKEND_SLOT,
                    cause: CandidateSelectionTerminalCause::CandidateRankOutOfRange { operands },
                });
        }
        let mut metrics = self.producer.take_metrics();
        metrics.ranking_duration += ranking_elapsed;

        let observed_solutions = self.observed_solutions;
        let problem = self.context.index().problem().name.as_str();
        let solutions = std::mem::take(&mut self.solutions);
        let residual_evidence = std::mem::take(&mut self.evidence);
        let common = super::encoding::common_evidence_for_stop(
            self.context,
            request_scope_stop(stop, self.context.budget()),
        );
        PoolOutcomeProjection::builder()
            .status(status)
            .problem(problem)
            .common(common)
            .residual_evidence(CandidateSelectionResidualEvidence::from_events(
                residual_evidence,
            ))
            .observed_solutions(observed_solutions)
            .solutions(solutions)
            .metrics(metrics)
            .build()
            .into_outcome()
    }
}

enum PoolControl {
    Continue,
    Stop(CandidateSelectionTerminationDisposition),
}

fn rerank_solutions(
    solutions: &mut [CandidateSelectionSolution],
) -> Result<(), constraint_solver_core::PortableRankOverflowOperands> {
    solutions.sort_by(|left, right| {
        left.score
            .values()
            .cmp(right.score.values())
            .then_with(|| left.assignment.choices.cmp(&right.assignment.choices))
    });
    for (rank_index, solution) in solutions.iter_mut().enumerate() {
        solution.rank = u64::try_from(rank_index).map_err(|_error| {
            constraint_solver_core::PortableRankOverflowOperands::from_source_index(
                rank_index,
                0,
                u64::MAX,
            )
        })?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "candidate_selection_pool/tests.rs"]
mod tests;
