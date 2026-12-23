// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Report producers behind the Pumpkin candidate-selection pool loop.
//!
//! The pool loop asks a producer for one solve report per pool slot. Each slot
//! rebuilds the model and replays every earlier exact-assignment exclusion.
//! Exact lexicographic canonicalization permanently fixes objective and rank
//! variables inside that ephemeral session.

#![allow(
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "rustfmt rewrites pub(in crate) to pub(crate), while plain pub would leak private-module helpers"
)]

use std::time::Duration;

use constraint_solver_core::{
    BackendEvidence, CandidateSelectionOutcome, CandidateSelectionPoolPhaseMetrics,
    CandidateSelectionReport, CandidateSelectionTerminationDisposition, CpSolveBudget,
    candidate_selection::backend_index::CandidateKey,
};
use pumpkin_core::termination::Instant;

use super::{CandidateSolveContext, session::SelectionSolveSession};

/// A completed pool stage with the stop carried from the outcome producer.
pub(in crate::candidate_selection) struct PoolStage {
    report: CandidateSelectionReport,
    stop: CandidateSelectionTerminationDisposition,
}

impl PoolStage {
    pub(in crate::candidate_selection) const fn report(&self) -> &CandidateSelectionReport {
        &self.report
    }

    pub(in crate::candidate_selection) fn into_parts(
        self,
    ) -> (
        CandidateSelectionReport,
        CandidateSelectionTerminationDisposition,
    ) {
        (self.report, self.stop)
    }

    #[cfg(test)]
    pub(in crate::candidate_selection) fn with_stop_for_test(
        mut self,
        stop: CandidateSelectionTerminationDisposition,
    ) -> Self {
        self.stop = stop;
        self
    }
}

impl From<CandidateSelectionOutcome> for PoolStage {
    fn from(outcome: CandidateSelectionOutcome) -> Self {
        let stop = outcome.termination().clone();
        Self {
            report: outcome.into_report(),
            stop,
        }
    }
}

/// Produces one candidate-selection report per pool slot and records the
/// translation, exclusion, and solve phases it performed.
pub(in crate::candidate_selection) trait PoolReportProducer {
    /// Solves the next pool slot with all listed assignments excluded.
    fn next_report(
        &mut self,
        excluded_assignments: &[Vec<CandidateKey>],
        requested_budget: CpSolveBudget,
        budget_after_setup: &dyn Fn() -> Option<CpSolveBudget>,
    ) -> PoolStage;

    /// Returns the phase metrics recorded so far, resetting the recorder.
    fn take_metrics(&mut self) -> CandidateSelectionPoolPhaseMetrics;
}

/// Posts every exclusion not yet on the session, then solves within budget.
///
/// `posted_count` tracks how many leading entries of `excluded_assignments`
/// are already posted; it advances as exclusions land so a retained session
/// never replays them.
enum PreparedTranslation<'problem> {
    Ready(Box<SelectionSolveSession<'problem>>),
    Rejected(
        CandidateSolveContext<'problem>,
        Box<crate::runtime::TranslationFailure>,
    ),
}

fn request_budget(callback: &dyn Fn() -> Option<CpSolveBudget>) -> Option<CpSolveBudget> {
    callback()
}

fn exclude_and_solve(
    prepared: PreparedTranslation<'_>,
    excluded_assignments: &[Vec<CandidateKey>],
    requested_budget: CpSolveBudget,
    posted_count: &mut usize,
    budget_after_setup: &dyn Fn() -> Option<CpSolveBudget>,
    metrics: &mut PoolPhaseRecorder,
) -> PoolStage {
    let mut session = match prepared {
        PreparedTranslation::Ready(session) => session,
        PreparedTranslation::Rejected(context, error) => {
            let Some(budget) = request_budget(budget_after_setup) else {
                return super::encoding::terminal_report(
                    context.single_with_budget(requested_budget),
                    constraint_solver_core::CandidateSelectionStatus::Unknown,
                    Vec::new(),
                )
                .into();
            };
            return match *error {
                crate::runtime::TranslationFailure::Unsupported(_reason) => {
                    super::encoding::unsupported_report(
                        context.single_with_budget(budget),
                        constraint_solver_core::CandidateSelectionTerminalCause::BackendDiagnostic {
                            cause: constraint_solver_core::BackendDiagnosticCause::TranslationUnsupported {
                                phase: constraint_solver_core::BackendDiagnosticPhase::CandidateSelectionTranslation,
                            },
                        },
                    )
                    .into()
                }
                crate::runtime::TranslationFailure::CandidateSelection(cause) => {
                    super::encoding::unsupported_report(
                        context.single_with_budget(budget),
                        cause,
                    )
                    .into()
                }
                crate::runtime::TranslationFailure::Infeasible(_) => {
                    super::encoding::terminal_report(
                        context.single_with_budget(budget),
                        constraint_solver_core::CandidateSelectionStatus::Infeasible,
                        Vec::new(),
                    )
                    .into()
                }
            };
        }
    };
    while *posted_count < excluded_assignments.len() {
        let selected = &excluded_assignments[*posted_count];
        let (posted, exclusion_elapsed) = timed(|| session.exclude_assignment(selected));
        metrics.record_exclusion_post(exclusion_elapsed);
        match posted {
            Ok(()) => *posted_count += 1,
            Err(error) => {
                let Some(effective_budget) = request_budget(budget_after_setup) else {
                    return session.budget_exhausted_report(requested_budget).into();
                };
                return match error {
                    crate::runtime::TranslationFailure::Unsupported(_reason) => {
                        super::encoding::unsupported_report(
                            session.context().single_with_budget(effective_budget),
                            constraint_solver_core::CandidateSelectionTerminalCause::BackendDiagnostic {
                                cause: constraint_solver_core::BackendDiagnosticCause::TranslationUnsupported {
                                    phase: constraint_solver_core::BackendDiagnosticPhase::CandidateSelectionTranslation,
                                },
                            },
                        )
                        .into()
                    }
                    crate::runtime::TranslationFailure::CandidateSelection(cause) => {
                        super::encoding::unsupported_report(
                            session.context().single_with_budget(effective_budget),
                            cause,
                        )
                        .into()
                    }
                    crate::runtime::TranslationFailure::Infeasible(_) => {
                        super::encoding::terminal_report(
                            session.context().single_with_budget(effective_budget),
                            constraint_solver_core::CandidateSelectionStatus::Infeasible,
                            Vec::new(),
                        )
                        .into()
                    }
                };
            }
        }
    }
    let Some(effective_budget) = request_budget(budget_after_setup) else {
        return session.budget_exhausted_report(requested_budget).into();
    };
    let (outcome, solve_elapsed) = timed(|| session.solve(effective_budget));
    let stage = PoolStage::from(outcome);
    metrics.record_solve(solve_elapsed, canonical_subsolve_count(&stage.report));
    stage
}

#[cfg(test)]
mod tests {
    use super::request_budget;
    use constraint_solver_core::CpSolveBudget;
    use std::cell::Cell;

    #[test]
    fn deferred_budget_callback_is_called_once_after_setup_marker() {
        let setup_complete = Cell::new(false);
        let calls = Cell::new(0_u8);
        let callback = || {
            assert!(setup_complete.get());
            calls.set(calls.get() + 1);
            Some(CpSolveBudget::Unbounded)
        };
        setup_complete.set(true);
        assert_eq!(request_budget(&callback), Some(CpSolveBudget::Unbounded));
        assert_eq!(calls.get(), 1);
    }
}

/// Rebuilds the model and replays all exclusions for every pool slot.
///
/// A fresh session prevents canonical fixes from one slot leaking into the next.
pub(in crate::candidate_selection) struct RetranslatingProducer<'problem> {
    context: CandidateSolveContext<'problem>,
    metrics: PoolPhaseRecorder,
}

impl<'problem> RetranslatingProducer<'problem> {
    pub(in crate::candidate_selection) fn new(context: CandidateSolveContext<'problem>) -> Self {
        Self {
            context,
            metrics: PoolPhaseRecorder::default(),
        }
    }
}

impl PoolReportProducer for RetranslatingProducer<'_> {
    fn next_report(
        &mut self,
        excluded_assignments: &[Vec<CandidateKey>],
        requested_budget: CpSolveBudget,
        budget_after_setup: &dyn Fn() -> Option<CpSolveBudget>,
    ) -> PoolStage {
        let (translated, translate_elapsed) =
            timed(|| SelectionSolveSession::translate(self.context));
        self.metrics.record_translation(translate_elapsed);
        let prepared = match translated {
            Ok(session) => PreparedTranslation::Ready(Box::new(session)),
            Err(error) => PreparedTranslation::Rejected(self.context, Box::new(error)),
        };
        let mut posted_count = 0;
        exclude_and_solve(
            prepared,
            excluded_assignments,
            requested_budget,
            &mut posted_count,
            budget_after_setup,
            &mut self.metrics,
        )
    }

    fn take_metrics(&mut self) -> CandidateSelectionPoolPhaseMetrics {
        self.metrics.take()
    }
}

/// Accumulates pool phase counters and durations.
#[derive(Debug, Default)]
pub(in crate::candidate_selection) struct PoolPhaseRecorder {
    metrics: CandidateSelectionPoolPhaseMetrics,
}

impl PoolPhaseRecorder {
    fn record_translation(&mut self, elapsed: Duration) {
        self.metrics.translation_count += 1;
        self.metrics.translation_duration += elapsed;
    }

    fn record_exclusion_post(&mut self, elapsed: Duration) {
        self.metrics.exclusion_post_count += 1;
        self.metrics.exclusion_duration += elapsed;
    }

    fn record_solve(&mut self, elapsed: Duration, subsolve_count: u64) {
        self.metrics.solve_count = self.metrics.solve_count.saturating_add(subsolve_count);
        self.metrics.solve_duration += elapsed;
    }

    fn take(&mut self) -> CandidateSelectionPoolPhaseMetrics {
        std::mem::take(&mut self.metrics)
    }
}

fn canonical_subsolve_count(report: &CandidateSelectionReport) -> u64 {
    report
        .evidence()
        .iter()
        .find_map(|evidence| match evidence {
            BackendEvidence::CandidateSelectionCanonicalization {
                semantic_subsolves,
                tie_break_subsolves,
                ..
            } => u64::try_from(semantic_subsolves.saturating_add(*tie_break_subsolves)).ok(),
            BackendEvidence::ObjectiveWeightQuantization { .. }
            | BackendEvidence::CapabilityClaim { .. }
            | BackendEvidence::SolveBudget { .. }
            | BackendEvidence::SolveBudgetScope { .. }
            | BackendEvidence::AssignmentsVisited { .. }
            | BackendEvidence::AssignmentsVisitedUnavailable { .. }
            | BackendEvidence::EncodingMetric { .. }
            | BackendEvidence::CandidateSelectionProblemShape { .. }
            | BackendEvidence::CandidateSelectionPoolRequest { .. }
            | BackendEvidence::CandidateSelectionSearchTermination { .. }
            | BackendEvidence::CandidateSelectionRetainedContradiction { .. }
            | BackendEvidence::CandidateSelectionSearchWork { .. }
            | BackendEvidence::CandidateSelectionSearchWorkNotStarted { .. }
            | BackendEvidence::CandidateSelectionSearchWorkUnavailable { .. }
            | BackendEvidence::CandidateSelectionBackendFailureCause { .. }
            | BackendEvidence::CandidateSelectionTerminalCause { .. }
            | BackendEvidence::CandidateSelectionDomainWidth { .. }
            | BackendEvidence::ObjectivePresence { .. }
            | BackendEvidence::EncodingKind { .. }
            | BackendEvidence::BackendDiagnostic { .. } => None,
        })
        .filter(|count| *count > 0)
        .unwrap_or(1)
}

/// Runs a closure and returns its result with the elapsed wall-clock time.
pub(in crate::candidate_selection) fn timed<T>(action: impl FnOnce() -> T) -> (T, Duration) {
    let started = Instant::now();
    let value = action();
    (value, started.elapsed())
}
