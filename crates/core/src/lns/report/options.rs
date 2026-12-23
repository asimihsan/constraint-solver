// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic LNS run configuration.

use serde::{Deserialize, Serialize};

use crate::{EvaluatedScore, MultiLevelAcceptancePolicyConfig, TabuKey, budget::SearchBudget};

use super::super::{
    LnsArchiveOptions, LnsExplorationConfig, LnsFinalStatePolicy, PreLnsOperatorScheduleConfig,
    ProposalRefinementScheduleConfig, memory::LnsMemoryOptions,
};
pub use constraint_solver_model::LnsEvidenceKind;

/// Options for a deterministic LNS run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsOptions {
    /// Iteration budget and deterministic seed.
    pub budget: SearchBudget,
    /// Maximum number of final violations to include.
    pub violation_limit: usize,
    /// Evidence source category.
    pub evidence_kind: LnsEvidenceKind,
    /// Candidate acceptance policy.
    pub acceptance: MultiLevelAcceptancePolicyConfig,
    /// Optional model-feasible multi-level target checked by LNS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_score: Option<EvaluatedScore>,
    /// Final mutable-state policy.
    #[serde(default)]
    pub final_state_policy: LnsFinalStatePolicy,
    /// Candidate-memory policy.
    #[serde(default)]
    pub memory: LnsMemoryOptions,
    /// Complete-state archive and restart policy.
    #[serde(default = "LnsArchiveOptions::disabled")]
    pub archive: LnsArchiveOptions,
    /// Optional exploration phase policy applied at startup and after restarts.
    #[serde(default)]
    pub exploration: LnsExplorationConfig,
    /// Ordered caller-defined pre-LNS role schedule.
    #[serde(default)]
    pub pre_lns_operators: PreLnsOperatorScheduleConfig,
    /// Ordered caller-defined proposal-refinement schedule.
    #[serde(default)]
    pub proposal_refiners: ProposalRefinementScheduleConfig,
}

impl LnsOptions {
    /// Creates iteration-limited synthetic-fixture options.
    #[must_use]
    pub const fn synthetic(seed: u64, max_iterations: u64) -> Self {
        Self {
            budget: SearchBudget::iterations(seed, max_iterations),
            violation_limit: 5,
            evidence_kind: LnsEvidenceKind::SyntheticFixture,
            acceptance: MultiLevelAcceptancePolicyConfig::Greedy,
            target_score: None,
            final_state_policy: LnsFinalStatePolicy::LastAccepted,
            memory: LnsMemoryOptions::disabled(),
            archive: LnsArchiveOptions::robust_default(),
            exploration: LnsExplorationConfig::disabled(),
            pre_lns_operators: PreLnsOperatorScheduleConfig::disabled(),
            proposal_refiners: ProposalRefinementScheduleConfig::disabled(),
        }
    }

    /// Sets the final violation evidence limit.
    #[must_use]
    pub const fn with_violation_limit(mut self, violation_limit: usize) -> Self {
        self.violation_limit = violation_limit;
        self
    }

    /// Sets the candidate acceptance policy.
    #[must_use]
    pub const fn with_acceptance(mut self, acceptance: MultiLevelAcceptancePolicyConfig) -> Self {
        self.acceptance = acceptance;
        self
    }

    /// Sets the model-feasible target score for LNS termination.
    #[must_use]
    pub fn with_target_score(mut self, target_score: EvaluatedScore) -> Self {
        self.target_score = Some(target_score);
        self
    }

    /// Sets the final mutable-state policy.
    #[must_use]
    pub const fn with_final_state_policy(
        mut self,
        final_state_policy: LnsFinalStatePolicy,
    ) -> Self {
        self.final_state_policy = final_state_policy;
        self
    }

    /// Sets the candidate-memory policy.
    #[must_use]
    pub fn with_memory(mut self, memory: LnsMemoryOptions) -> Self {
        self.memory = memory;
        self
    }

    /// Sets the complete-state archive and restart policy.
    #[must_use]
    pub const fn with_archive(mut self, archive: LnsArchiveOptions) -> Self {
        self.archive = archive;
        self
    }

    /// Sets optional startup/restart exploration behavior.
    #[must_use]
    pub fn with_exploration(mut self, exploration: LnsExplorationConfig) -> Self {
        self.exploration = exploration;
        self
    }

    /// Sets the ordered caller-defined pre-LNS schedule.
    #[must_use]
    pub fn with_pre_lns_operators(mut self, schedule: PreLnsOperatorScheduleConfig) -> Self {
        self.pre_lns_operators = schedule;
        self
    }

    /// Sets the ordered caller-defined proposal-refinement schedule.
    #[must_use]
    pub fn with_proposal_refiners(mut self, schedule: ProposalRefinementScheduleConfig) -> Self {
        self.proposal_refiners = schedule;
        self
    }

    /// Stops after this many completed iterations while scheduling against
    /// the full horizon, making the run a prefix of the unchecked run.
    #[must_use]
    pub const fn with_checkpoint_iterations(mut self, checkpoint_iterations: u64) -> Self {
        self.budget.checkpoint_iterations = Some(checkpoint_iterations);
        self
    }

    /// Enables bounded repeat-state detection.
    #[must_use]
    pub const fn with_repeat_window(mut self, repeat_window: usize) -> Self {
        self.memory.repeat_window = repeat_window;
        self
    }

    /// Enables repair tabu memory with the supplied tenure.
    #[must_use]
    pub const fn with_tabu_tenure(mut self, tabu_tenure: u64) -> Self {
        self.memory.tabu_tenure = tabu_tenure;
        self
    }

    /// Replaces the initial tabu keys checked before the first repair iteration.
    #[must_use]
    pub fn with_initial_tabu_keys(mut self, keys: Vec<TabuKey>) -> Self {
        self.memory = self.memory.with_initial_tabu_keys(keys);
        self
    }

    /// Appends one initial tabu key checked before the first repair iteration.
    #[must_use]
    pub fn with_initial_tabu_key(mut self, key: TabuKey) -> Self {
        self.memory = self.memory.with_initial_tabu_key(key);
        self
    }
}
