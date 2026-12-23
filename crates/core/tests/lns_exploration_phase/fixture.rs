// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shared deterministic exploration fixture helpers.

use std::cell::{Cell, RefCell};

use super::PhaseToy;
use constraint_solver_core::{
    EntityId, LnsExplorationSequenceStepKey, LnsLifecycleEvent, LnsLifecycleObserver,
    LnsProblem as _, Neighborhood,
};

/// Builds the canonical zero-repeat sequence keys used by this fixture.
pub fn step_keys(identities: &[&str]) -> Vec<LnsExplorationSequenceStepKey> {
    identities
        .iter()
        .map(|identity| LnsExplorationSequenceStepKey::new(*identity, 0))
        .collect()
}

/// Resolves the deterministic target value for one fixture subproblem.
pub fn target_focus(subproblem_name: &str, fallback: i64) -> Option<i64> {
    Some(match subproblem_name {
        "setup@10" | "setup@8" | "setup@9" => 8,
        "finish@10" | "finish@9" | "noise@8" | "noise@9" => 9,
        "noise@10" => 11,
        "bad@8" => 10,
        "finish@8" => 0,
        _ if subproblem_name.ends_with("@10") => fallback,
        _ => return None,
    })
}

/// Builds a neighborhood containing this fixture's canonical focus entity.
pub fn neighborhood(name: &str) -> Neighborhood {
    Neighborhood::new(name, vec![EntityId::from(super::FOCUS)])
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ObservedSearch {
    Completed(u64),
    Ending {
        completed_iterations: u64,
        stop_reason: constraint_solver_core::StopReason,
        score: constraint_solver_core::EvaluatedScore,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SearchObservations(RefCell<Option<Vec<ObservedSearch>>>);

impl SearchObservations {
    pub(super) const fn new() -> Self {
        Self(RefCell::new(None))
    }
}

impl PhaseToy {
    pub(super) const fn new(focus: i64) -> Self {
        Self {
            focus,
            snapshot_available: true,
            snapshot_focus: None,
            fingerprint_available: true,
            trial_fingerprint_available: true,
            trial_active: Cell::new(false),
            trial_application_count: Cell::new(0),
            trial_fingerprint_call_count: Cell::new(0),
            search_observations: SearchObservations::new(),
        }
    }

    pub(super) fn record_search_observations(&self) {
        self.search_observations.0.replace(Some(Vec::new()));
    }

    pub(super) fn assert_search_observations(&self, report: &constraint_solver_core::LnsReport) {
        let mut expected = report
            .iterations
            .iter()
            .map(|step| ObservedSearch::Completed(step.iteration))
            .collect::<Vec<_>>();
        expected.push(ObservedSearch::Ending {
            completed_iterations: report
                .iterations
                .last()
                .map_or(0, |step| step.iteration + 1),
            stop_reason: report.stop_reason,
            score: report.latest_accepted_score.clone(),
        });
        assert_eq!(
            self.search_observations.0.take(),
            Some(expected),
            "observe each completed checkpoint and the ending exactly once"
        );
    }

    pub(super) fn capture_search(
        &self,
        observation: constraint_solver_core::LnsSearchObservation<'_>,
    ) {
        use constraint_solver_core::LnsSearchObservation;
        let mut storage = self.search_observations.0.borrow_mut();
        let Some(capture) = storage.as_mut() else {
            return;
        };
        assert!(
            !self.trial_active.get(),
            "observation must follow trial rollback or commit"
        );
        capture.push(match observation {
            LnsSearchObservation::CompletedIteration {
                iteration,
                current_score,
                ..
            } => {
                assert_eq!(
                    current_score,
                    &self.current_score(),
                    "reported score must match the restored problem state"
                );
                ObservedSearch::Completed(iteration.iteration)
            }
            LnsSearchObservation::BeforeTerminalRestore {
                completed_iterations,
                stop_reason,
                current_score,
                ..
            } => {
                assert_eq!(
                    current_score,
                    &self.current_score(),
                    "reported score must match the restored problem state"
                );
                ObservedSearch::Ending {
                    completed_iterations,
                    stop_reason,
                    score: current_score.clone(),
                }
            }
        });
    }
}

#[derive(Default)]
pub(super) struct NoopObserver;

impl LnsLifecycleObserver for NoopObserver {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}
