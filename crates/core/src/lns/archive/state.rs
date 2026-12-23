// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![expect(
    clippy::multiple_inherent_impl,
    reason = "archive restart behavior is split into a focused module"
)]

use std::collections::BTreeMap;

use crate::{DeterministicRng, EvaluatedScore, LnsArchiveDiversityKey, LnsLifecycleObserver};

use super::{
    events::{archive_event, unavailable_event},
    options::{LnsArchiveInsertionPolicy, LnsArchiveOptions},
    report::{
        LNS_ARCHIVE_REPORT_SCHEMA_VERSION, LnsArchiveEntryReport, LnsArchiveEvent,
        LnsArchiveEventKind, LnsArchiveReport, LnsArchiveRetentionMode, LnsArchiveStatus,
    },
};
#[path = "state/origin.rs"]
mod origin;
#[path = "state/restart.rs"]
mod restart;
#[path = "state/restore.rs"]
mod restore;
use crate::{
    LnsIterationReport,
    lns::{orchestrator::LnsProblem, score_state::LnsScoreStateError},
};

const ARCHIVE_RNG_STREAM: &str = "lns-archive-restart";
#[path = "lifecycle.rs"]
mod lifecycle;
#[path = "selection.rs"]
mod selection;
#[path = "sorting.rs"]
mod sorting;
#[path = "status.rs"]
mod status;

#[derive(Clone, Debug)]
struct ArchivedState<StateSnapshot> {
    snapshot: StateSnapshot,
    report: LnsArchiveEntryReport,
    objective_state: Option<crate::lns::objective_evidence::StoredObjectiveState>,
}

#[derive(Clone, Debug)]
pub(in crate::lns) struct LnsArchiveState<StateSnapshot> {
    options: LnsArchiveOptions,
    status: LnsArchiveStatus,
    entries: Vec<ArchivedState<StateSnapshot>>,
    non_improving_iterations: u64,
    round_robin_cursor: usize,
    rng: DeterministicRng,
    unavailable_reported: bool,
}

#[derive(Default)]
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "consumed by the archive and run orchestration"
)]
pub(in crate::lns) struct ArchiveIteration {
    pub(in crate::lns) events: Vec<LnsArchiveEvent>,
    pub(in crate::lns) prior_accepted_before_residue: Option<EvaluatedScore>,
}

impl<StateSnapshot: Clone> LnsArchiveState<StateSnapshot> {
    pub(in crate::lns) fn new<P>(problem: &P, options: LnsArchiveOptions, seed: u64) -> Self
    where
        P: LnsProblem<StateSnapshot = StateSnapshot>,
    {
        let status = status::archive_status(problem, &options);
        Self {
            options,
            status,
            entries: Vec::new(),
            non_improving_iterations: 0,
            round_robin_cursor: 0,
            rng: DeterministicRng::with_stream(seed, ARCHIVE_RNG_STREAM),
            unavailable_reported: false,
        }
    }

    pub(in crate::lns) fn finish(self) -> LnsArchiveReport {
        LnsArchiveReport {
            schema_version: LNS_ARCHIVE_REPORT_SCHEMA_VERSION,
            status: self.status,
            capacity: self.options.capacity,
            restart_after_non_improving_iterations: self
                .options
                .restart_after_non_improving_iterations,
            insertion_policy: self.options.insertion_policy,
            selection_policy: self.options.selection_policy,
            entries: sorting::sorted_entry_reports(&self.entries),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "archive transition receives lifecycle and objective authorities explicitly"
    )]
    pub(in crate::lns) fn after_iteration<P>(
        &mut self,
        problem: &mut P,
        report: &LnsIterationReport,
        best_improved: bool,
        current_score: &mut EvaluatedScore,
        observer: &mut dyn LnsLifecycleObserver,
        objective_authority: &mut crate::lns::objective_evidence::ObjectiveRuntimeAuthority<'_, P>,
    ) -> Result<ArchiveIteration, crate::LnsRunError>
    where
        P: LnsProblem<StateSnapshot = StateSnapshot>,
    {
        let mut events = Vec::new();
        if self.status != LnsArchiveStatus::Enabled {
            self.record_unavailable_once(report.iteration, &mut events);
            lifecycle::observe_archive_events(observer, &events);
            return Ok(ArchiveIteration {
                events,
                ..ArchiveIteration::default()
            });
        }

        if report.accepted {
            let objective_state = objective_authority.current_pair();
            if objective_authority.is_enabled() && objective_state.is_none() {
                return Err(crate::ArchiveObjectiveRestoreError {
                    primary: crate::ObjectiveRestoreCaptureError::MissingStoredPair,
                    compensation: None,
                }
                .into());
            }
            let inserted = self.insert_current_state(problem, report, objective_state)?;
            lifecycle::observe_archive_events(observer, &inserted);
            events.extend(inserted);
        }
        self.update_stagnation(best_improved);
        if !self.should_restart() {
            return Ok(ArchiveIteration {
                events,
                ..ArchiveIteration::default()
            });
        }
        let restart = self.restart_from_archive(
            problem,
            report.iteration,
            current_score,
            observer,
            objective_authority,
        )?;
        events.extend(restart.events);
        Ok(ArchiveIteration {
            events,
            prior_accepted_before_residue: restart.prior_accepted_before_residue,
        })
    }

    fn record_unavailable_once(&mut self, iteration: u64, events: &mut Vec<LnsArchiveEvent>) {
        if self.status == LnsArchiveStatus::Disabled || self.unavailable_reported {
            return;
        }
        self.unavailable_reported = true;
        events.push(unavailable_event(iteration, self.options.capacity));
    }

    fn insert_current_state<P>(
        &mut self,
        problem: &P,
        report: &LnsIterationReport,
        objective_state: Option<crate::lns::objective_evidence::StoredObjectiveState>,
    ) -> Result<Vec<LnsArchiveEvent>, LnsScoreStateError>
    where
        P: LnsProblem<StateSnapshot = StateSnapshot>,
    {
        let Some(fingerprint) = problem.state_fingerprint() else {
            self.status = LnsArchiveStatus::FingerprintUnavailable;
            return Ok(self.unavailable_event(report.iteration));
        };

        let authoritative_score = objective_state
            .as_ref()
            .map_or_else(|| problem.current_score(), |state| state.score.clone());
        let entry_report = LnsArchiveEntryReport {
            fingerprint,
            score: report
                .post_apply_score
                .clone()
                .unwrap_or_else(|| authoritative_score.clone()),
            accepted_iteration: report.iteration,
            originating_proposal: origin::selected_proposal(report),
            last_selected_iteration: None,
            source_selector: report.neighborhood.selector_id.clone(),
            source_neighborhood: report.neighborhood.name.clone(),
            diversity_key: problem.archive_diversity_key(),
        };
        status::validate_entry(&entry_report.score, &authoritative_score)?;
        let should_store_snapshot = self
            .entries
            .iter()
            .find(|entry| entry.report.fingerprint == entry_report.fingerprint)
            .is_none_or(|entry| sorting::score_is_better(&entry_report.score, &entry.report.score));
        let snapshot = should_store_snapshot
            .then(|| problem.snapshot_state())
            .flatten();
        if should_store_snapshot && snapshot.is_none() {
            self.status = LnsArchiveStatus::SnapshotUnavailable;
            return Ok(self.unavailable_event(report.iteration));
        }
        Ok(self.upsert_entry(snapshot, entry_report, objective_state, report.iteration))
    }

    fn upsert_entry(
        &mut self,
        maybe_snapshot: Option<StateSnapshot>,
        report: LnsArchiveEntryReport,
        objective_state: Option<crate::lns::objective_evidence::StoredObjectiveState>,
        iteration: u64,
    ) -> Vec<LnsArchiveEvent> {
        let causing_proposal = report.originating_proposal.clone();
        if let Some(existing_index) = self
            .entries
            .iter()
            .position(|entry| entry.report.fingerprint == report.fingerprint)
        {
            let existing = &mut self.entries[existing_index];
            if sorting::score_is_better(&report.score, &existing.report.score) {
                let Some(replacement_snapshot) = maybe_snapshot else {
                    return Vec::new();
                };
                existing.snapshot = replacement_snapshot;
                existing.objective_state = objective_state;
                existing.report.score.clone_from(&report.score);
                existing.report.accepted_iteration = report.accepted_iteration;
                existing
                    .report
                    .originating_proposal
                    .clone_from(&report.originating_proposal);
                existing
                    .report
                    .source_selector
                    .clone_from(&report.source_selector);
                existing
                    .report
                    .source_neighborhood
                    .clone_from(&report.source_neighborhood);
                existing
                    .report
                    .diversity_key
                    .clone_from(&report.diversity_key);
            }
            let merged = existing.report.clone();
            return vec![archive_event(
                iteration,
                LnsArchiveEventKind::DuplicateMerged,
                &merged,
                self.entries.len(),
                self.options.capacity,
                Some(self.retention_mode()),
                causing_proposal,
            )];
        }

        let Some(new_snapshot) = maybe_snapshot else {
            return Vec::new();
        };
        self.entries.push(ArchivedState {
            snapshot: new_snapshot,
            report: report.clone(),
            objective_state,
        });
        let mut events = vec![archive_event(
            iteration,
            LnsArchiveEventKind::Inserted,
            &report,
            self.entries.len(),
            self.options.capacity,
            Some(self.retention_mode()),
            causing_proposal.clone(),
        )];
        if let Some(evicted) = self.evict_over_capacity() {
            events.push(archive_event(
                iteration,
                LnsArchiveEventKind::Evicted,
                &evicted.report,
                self.entries.len(),
                self.options.capacity,
                Some(self.retention_mode()),
                causing_proposal,
            ));
        }
        events
    }

    fn unavailable_event(&mut self, iteration: u64) -> Vec<LnsArchiveEvent> {
        let mut events = Vec::new();
        self.record_unavailable_once(iteration, &mut events);
        events
    }

    fn evict_over_capacity(&mut self) -> Option<ArchivedState<StateSnapshot>> {
        if self.entries.len() <= self.options.capacity {
            return None;
        }
        let index = self.eviction_index()?;
        Some(self.entries.remove(index))
    }

    fn eviction_index(&self) -> Option<usize> {
        let overrepresented = self.overrepresented_diversity_keys();
        self.entries
            .iter()
            .enumerate()
            .filter(|(_index, entry)| {
                overrepresented.is_empty()
                    || entry
                        .report
                        .diversity_key
                        .as_ref()
                        .is_some_and(|key| overrepresented.contains_key(key))
            })
            .max_by(|(left_index, left), (right_index, right)| {
                sorting::compare_for_eviction(left, *left_index, right, *right_index)
            })
            .map(|(index, _entry)| index)
    }

    fn overrepresented_diversity_keys(&self) -> BTreeMap<LnsArchiveDiversityKey, usize> {
        if self.options.insertion_policy == LnsArchiveInsertionPolicy::BestScoreOnly {
            return BTreeMap::new();
        }
        let mut counts = BTreeMap::new();
        for entry in &self.entries {
            if let Some(key) = &entry.report.diversity_key {
                *counts.entry(key.clone()).or_insert(0) += 1;
            }
        }
        counts.retain(|_key, count| *count > 1);
        counts
    }

    fn retention_mode(&self) -> LnsArchiveRetentionMode {
        if self.options.insertion_policy == LnsArchiveInsertionPolicy::BestScoreOnly {
            return LnsArchiveRetentionMode::ScoreOnly;
        }
        if self
            .entries
            .iter()
            .any(|entry| entry.report.diversity_key.is_some())
        {
            return LnsArchiveRetentionMode::DiversityPreserved;
        }
        LnsArchiveRetentionMode::ScoreOnlyFallback
    }

    const fn update_stagnation(&mut self, best_improved: bool) {
        if best_improved {
            self.non_improving_iterations = 0;
        } else {
            self.non_improving_iterations = self.non_improving_iterations.saturating_add(1);
        }
    }

    const fn should_restart(&self) -> bool {
        super::schedule::restart_due_after_non_improving(
            &self.options,
            self.non_improving_iterations,
        )
    }
}
