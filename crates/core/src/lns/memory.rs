// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Internal LNS candidate-memory helpers.

use std::collections::VecDeque;

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use crate::{EvaluatedScore, StateFingerprint, TabuKey, TabuMemory};

/// Candidate-memory policy for an LNS run.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsMemoryOptions {
    /// Number of accepted-state fingerprints retained for repeat detection.
    #[serde(default)]
    pub repeat_window: usize,
    /// Number of iterations a tabu key remains active after acceptance.
    #[serde(default)]
    pub tabu_tenure: u64,
    /// Tabu keys active when iteration `0` starts.
    #[serde(default)]
    pub initial_tabu_keys: Vec<TabuKey>,
}

impl LnsMemoryOptions {
    /// Creates disabled memory options.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            repeat_window: 0,
            tabu_tenure: 0,
            initial_tabu_keys: Vec::new(),
        }
    }

    /// Creates memory options with bounded repeat-state detection.
    #[must_use]
    pub const fn repeat_window(repeat_window: usize) -> Self {
        Self {
            repeat_window,
            tabu_tenure: 0,
            initial_tabu_keys: Vec::new(),
        }
    }

    /// Sets repair tabu tenure.
    #[must_use]
    pub const fn with_tabu_tenure(mut self, tabu_tenure: u64) -> Self {
        self.tabu_tenure = tabu_tenure;
        self
    }

    /// Replaces the initial tabu keys checked before the first repair iteration.
    #[must_use]
    pub fn with_initial_tabu_keys(mut self, keys: Vec<TabuKey>) -> Self {
        self.initial_tabu_keys = keys;
        self
    }

    /// Appends one initial tabu key checked before the first repair iteration.
    #[must_use]
    pub fn with_initial_tabu_key(mut self, key: TabuKey) -> Self {
        self.initial_tabu_keys.push(key);
        self
    }

    /// Returns whether repeat-state detection is enabled.
    #[must_use]
    pub const fn detects_repeats(&self) -> bool {
        self.repeat_window > 0
    }

    /// Returns whether tabu filtering is enabled.
    #[must_use]
    pub const fn filters_tabu(&self) -> bool {
        self.tabu_tenure > 0
    }
}

/// Candidate-memory evidence emitted for one repaired LNS candidate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsMemoryReport {
    /// Fingerprint before applying the repaired candidate, when supplied.
    pub pre_fingerprint: Option<StateFingerprint>,
    /// Fingerprint after applying the repaired candidate, when supplied.
    pub post_fingerprint: Option<StateFingerprint>,
    /// Repeat-state evidence, when repeat detection was configured.
    pub repeat: Option<RepeatStateReport>,
    /// Tabu evidence, when tabu keys were supplied and tabu was configured.
    pub tabu: Option<TabuReport>,
}

impl LnsMemoryReport {
    /// Returns whether the memory report contains any evidence.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.pre_fingerprint.is_none()
            && self.post_fingerprint.is_none()
            && self.repeat.is_none()
            && self.tabu.is_none()
    }
}

/// Repeat-state evidence for a repaired candidate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepeatStateReport {
    /// Configured accepted-state memory window.
    pub repeat_window: usize,
    /// Candidate fingerprint checked against accepted-state memory.
    pub fingerprint: StateFingerprint,
    /// Prior accepted iteration for repeated fingerprints.
    ///
    /// When [`Self::repeated`] is true, `None` means the repeated fingerprint is
    /// the seed state. When [`Self::repeated`] is false, `None` means no
    /// retained prior fingerprint was found.
    pub previous_iteration: Option<u64>,
    /// Score of the current accepted state before repair.
    pub current_score: EvaluatedScore,
    /// Score of the repaired candidate after domain application.
    pub candidate_score: EvaluatedScore,
    /// Best domain-owned score before the memory decision.
    pub best_score: EvaluatedScore,
    /// Whether the candidate revisited a retained accepted-state fingerprint.
    pub repeated: bool,
}

/// Tabu evidence for a repaired candidate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TabuReport {
    /// Configured tabu tenure.
    pub tenure: u64,
    /// Stable tabu keys supplied by the domain hook for this repair.
    pub keys: Vec<TabuKey>,
    /// Keys that were tabu at the current iteration.
    pub hit_keys: Vec<TabuKey>,
    /// Whether aspiration allowed the tabu candidate.
    pub aspiration: bool,
    /// Whether tabu memory rejected the candidate.
    pub rejected: bool,
}

/// Bounded accepted-state memory used for cycle detection.
///
/// `seen` may be a hash map despite the repo-wide ordered-iteration
/// determinism contract because it is only probed by key; the FIFO `order`
/// queue drives eviction and reports are built from lookups, so the map's
/// iteration order never escapes. `FxHashMap` is safe here because keys are
/// trusted internal fingerprints with no `HashDoS` surface.
#[derive(Clone, Debug)]
struct RepeatStateMemory {
    window: usize,
    seen: FxHashMap<StateFingerprint, SeenFingerprint>,
    order: VecDeque<StateFingerprint>,
}

impl RepeatStateMemory {
    fn new(window: usize) -> Self {
        Self {
            window,
            seen: FxHashMap::default(),
            order: VecDeque::new(),
        }
    }

    fn remember_seed(&mut self, fingerprint: StateFingerprint) {
        self.remember(fingerprint, None);
    }

    fn remember_accepted(&mut self, fingerprint: StateFingerprint, iteration: u64) {
        self.remember(fingerprint, Some(iteration));
    }

    fn check(
        &self,
        fingerprint: &StateFingerprint,
        current_score: &EvaluatedScore,
        candidate_score: &EvaluatedScore,
        best_score: &EvaluatedScore,
    ) -> Option<RepeatStateReport> {
        if self.window == 0 {
            return None;
        }
        let prior_iteration = self.seen.get(fingerprint).map(|seen| seen.iteration);
        Some(RepeatStateReport {
            repeat_window: self.window,
            fingerprint: fingerprint.clone(),
            previous_iteration: prior_iteration.flatten(),
            current_score: current_score.clone(),
            candidate_score: candidate_score.clone(),
            best_score: best_score.clone(),
            repeated: prior_iteration.is_some(),
        })
    }

    fn remember(&mut self, fingerprint: StateFingerprint, iteration: Option<u64>) {
        if self.window == 0 {
            return;
        }
        if let Some(seen) = self.seen.get_mut(&fingerprint) {
            seen.iteration = iteration;
            return;
        }
        self.evict_until_space();
        self.order.push_back(fingerprint.clone());
        self.seen.insert(fingerprint, SeenFingerprint { iteration });
    }

    fn evict_until_space(&mut self) {
        while self.order.len() >= self.window {
            let Some(expired) = self.order.pop_front() else {
                break;
            };
            self.seen.remove(&expired);
        }
    }
}

/// Candidate context used to build memory evidence after domain rescoring.
pub(in crate::lns) struct MemoryCandidate<'candidate> {
    pub pre_fingerprint: Option<StateFingerprint>,
    pub post_fingerprint: Option<StateFingerprint>,
    pub tabu_keys: Vec<TabuKey>,
    pub iteration: u64,
    pub current_score: &'candidate EvaluatedScore,
    pub candidate_score: &'candidate EvaluatedScore,
    pub best_score: &'candidate EvaluatedScore,
}

pub(in crate::lns) fn memory_report_for_candidate(
    memory: &LnsMemoryState,
    candidate: MemoryCandidate<'_>,
) -> Option<LnsMemoryReport> {
    let repeat = candidate.post_fingerprint.as_ref().and_then(|fingerprint| {
        memory.repeat_report(
            fingerprint,
            candidate.current_score,
            candidate.candidate_score,
            candidate.best_score,
        )
    });
    let tabu = memory.tabu_report(
        candidate.tabu_keys,
        candidate.iteration,
        candidate.candidate_score,
        candidate.best_score,
    );
    let report = LnsMemoryReport {
        pre_fingerprint: candidate.pre_fingerprint,
        post_fingerprint: candidate.post_fingerprint,
        repeat,
        tabu,
    };
    (!report.is_empty()).then_some(report)
}

pub(in crate::lns) fn memory_rejects(report: Option<&LnsMemoryReport>) -> bool {
    report.is_some_and(|memory_report| {
        memory_report
            .repeat
            .as_ref()
            .is_some_and(|repeat| repeat.repeated)
            || memory_report
                .tabu
                .as_ref()
                .is_some_and(|tabu| tabu.rejected)
    })
}

pub(in crate::lns) fn tabu_decision(
    has_hit: bool,
    candidate_score: &EvaluatedScore,
    best_score: &EvaluatedScore,
) -> (bool, bool) {
    let aspiration = has_hit && candidate_score.score.values() < best_score.score.values();
    (aspiration, has_hit && !aspiration)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct SeenFingerprint {
    iteration: Option<u64>,
}

/// LNS memory state for repeat fingerprints and repair tabu keys.
#[derive(Clone, Debug)]
pub(in crate::lns) struct LnsMemoryState {
    options: LnsMemoryOptions,
    repeat: RepeatStateMemory,
    tabu: TabuMemory,
}

impl LnsMemoryState {
    pub(in crate::lns) fn new(mut options: LnsMemoryOptions) -> Self {
        let mut tabu = TabuMemory::default();
        let initial_tabu_keys = std::mem::take(&mut options.initial_tabu_keys);
        if options.filters_tabu() {
            for key in initial_tabu_keys {
                tabu.remember_initial(key, options.tabu_tenure);
            }
        }
        Self {
            repeat: RepeatStateMemory::new(options.repeat_window),
            tabu,
            options,
        }
    }

    pub(in crate::lns) fn remember_seed(&mut self, fingerprint: StateFingerprint) {
        self.repeat.remember_seed(fingerprint);
    }

    pub(in crate::lns) const fn detects_repeats(&self) -> bool {
        self.options.detects_repeats()
    }

    pub(in crate::lns) const fn filters_tabu(&self) -> bool {
        self.options.filters_tabu()
    }

    pub(in crate::lns) fn expire_tabu(&mut self, iteration: u64) {
        self.tabu.expire(iteration);
    }

    pub(in crate::lns) fn repeat_report(
        &self,
        fingerprint: &StateFingerprint,
        current_score: &EvaluatedScore,
        candidate_score: &EvaluatedScore,
        best_score: &EvaluatedScore,
    ) -> Option<RepeatStateReport> {
        self.repeat
            .check(fingerprint, current_score, candidate_score, best_score)
    }

    pub(in crate::lns) fn tabu_report(
        &self,
        keys: Vec<TabuKey>,
        iteration: u64,
        candidate_score: &EvaluatedScore,
        best_score: &EvaluatedScore,
    ) -> Option<TabuReport> {
        if keys.is_empty() || !self.options.filters_tabu() {
            return None;
        }
        let hit_keys = keys
            .iter()
            .filter(|key| self.tabu.is_tabu(key, iteration))
            .cloned()
            .collect::<Vec<_>>();
        let (aspiration, rejected) =
            tabu_decision(!hit_keys.is_empty(), candidate_score, best_score);
        Some(TabuReport {
            tenure: self.options.tabu_tenure,
            keys,
            hit_keys,
            aspiration,
            rejected,
        })
    }

    pub(in crate::lns) fn remember_accepted(
        &mut self,
        fingerprint: Option<StateFingerprint>,
        keys: &[TabuKey],
        iteration: u64,
    ) {
        if let Some(accepted_fingerprint) = fingerprint {
            self.repeat
                .remember_accepted(accepted_fingerprint, iteration);
        }
        if self.options.filters_tabu() {
            for key in keys {
                self.tabu
                    .remember(key.clone(), iteration, self.options.tabu_tenure);
            }
        }
    }
}
