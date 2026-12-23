// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic runtime budgets.

use std::{num::NonZeroU64, time::Duration};

use serde::{Deserialize, Serialize};

mod projection;

pub use projection::CpSolveBudgetProjection;

use crate::EvaluatedScore;

/// Serialization version for deterministic search budgets and checkpoints.
pub const SEARCH_BUDGET_SCHEMA_VERSION: u32 = 2;

/// Scope at which a solve budget is reapplied.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SolveBudgetScope {
    /// One budget spans the entire request.
    WholeRequest,
    /// Every backend subsolve receives the declared budget independently.
    PerSubsolve,
}

/// Discriminated value projection preserving budget-family semantics.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CpSolveBudgetValue {
    /// No bound.
    Unbounded,
    /// Complete-assignment bound.
    Assignments(NonZeroU64),
    /// Deterministic solver-loop continuation-poll bound.
    SearchCycles(SearchCycleLimits),
    /// Wall-clock bound.
    Time(Duration),
}

/// Which kind of deterministic search cycle a limit bounds.
///
/// A search cycle is one poll of a solver's continuation hook, and there are
/// two kinds. **Branching** cycles are candidate trials: how far the search
/// descends. **Propagation** cycles are inference steps — singleton pops and
/// arc pops — taken between two trials.
///
/// They are named apart because a policy that propagates harder performs
/// orders of magnitude more propagation cycles for the same branching, so a
/// single counter over both cannot compare two policies: it varies the
/// budget's meaning at the same time as the policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum SearchCycleKind {
    /// Candidate trials — how far the search branches.
    Branching,
    /// Inference steps taken between two candidate trials.
    Propagation,
}

/// How a search-cycle budget is spread over the two kinds of cycle.
///
/// # Wire format
///
/// Serializes and deserializes only the tagged form — `{"Total": 20000}` or
/// `{"Split": {"branching": …, "propagation": …}}`. The retired scalar
/// form is available only through [`CpSolveBudgetLegacyV1`], whose explicit
/// name prevents an ordinary current envelope from silently accepting it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(into = "SearchCycleLimitsWire")]
pub enum SearchCycleLimits {
    /// One bound over both kinds together.
    ///
    /// This is the historical contract and what
    /// [`CpSolveBudget::search_cycle_limit`] still produces: a caller who does
    /// not care about the distinction supplies one number and gets exactly the
    /// stopping point it always had.
    Total(NonZeroU64),
    /// Independent bounds, so an experiment can hold one fixed while varying
    /// what the other measures.
    Split {
        /// Bound on candidate trials.
        branching: NonZeroU64,
        /// Bound on inference steps.
        propagation: NonZeroU64,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum TaggedSearchCycleLimits {
    Total(NonZeroU64),
    Split {
        branching: NonZeroU64,
        propagation: NonZeroU64,
    },
}

/// Current tagged search-cycle wire shape used for both serialization and
/// ordinary deserialization.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(transparent)]
struct SearchCycleLimitsWire(TaggedSearchCycleLimits);

impl From<SearchCycleLimits> for SearchCycleLimitsWire {
    fn from(limits: SearchCycleLimits) -> Self {
        Self(match limits {
            SearchCycleLimits::Total(limit) => TaggedSearchCycleLimits::Total(limit),
            SearchCycleLimits::Split {
                branching,
                propagation,
            } => TaggedSearchCycleLimits::Split {
                branching,
                propagation,
            },
        })
    }
}

impl<'de> Deserialize<'de> for SearchCycleLimits {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Ok(match SearchCycleLimitsWire::deserialize(deserializer)?.0 {
            TaggedSearchCycleLimits::Total(limit) => Self::Total(limit),
            TaggedSearchCycleLimits::Split {
                branching,
                propagation,
            } => Self::Split {
                branching,
                propagation,
            },
        })
    }
}

impl SearchCycleLimits {
    /// Returns the single total bound, when this is that shape.
    #[must_use]
    pub const fn total(self) -> Option<NonZeroU64> {
        match self {
            Self::Total(limit) => Some(limit),
            Self::Split { .. } => None,
        }
    }

    /// Returns the bound on one kind, when the two are bounded separately.
    #[must_use]
    pub const fn split(self, kind: SearchCycleKind) -> Option<NonZeroU64> {
        match (self, kind) {
            (Self::Total(_), _) => None,
            (Self::Split { branching, .. }, SearchCycleKind::Branching) => Some(branching),
            (Self::Split { propagation, .. }, SearchCycleKind::Propagation) => Some(propagation),
        }
    }

    /// Stable evidence label.
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Total(limit) => format!("search-cycle-limit:{}", limit.get()),
            Self::Split {
                branching,
                propagation,
            } => format!(
                "search-cycle-limit:branching={}:propagation={}",
                branching.get(),
                propagation.get()
            ),
        }
    }
}

/// Backend-neutral runtime budget for finite-domain CP solving.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CpSolveBudget {
    /// Run until the backend reaches a terminal result.
    Unbounded,
    /// Stop after visiting at most this many complete assignments.
    AssignmentLimit(NonZeroU64),
    /// Stop after this many deterministic solver search-loop polls.
    ///
    /// This is deliberately not an assignment or decision limit: backends
    /// that support it count calls to their documented termination hook. The
    /// payload says whether the count is one total or one per kind of cycle;
    /// see [`SearchCycleLimits`].
    SearchCycleLimit(SearchCycleLimits),
    /// Stop after this wall-clock duration when the backend supports time limits.
    TimeLimit(Duration),
}

/// Explicit reader for the v1 `CpSolveBudget` wire shape.
///
/// This type exists only at an archival migration boundary. Current
/// `CpSolveBudget` deserialization rejects `{"SearchCycleLimit": 20000}`;
/// callers reading a known v1 envelope must opt into this reader and then
/// immediately convert to the current typed budget.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CpSolveBudgetLegacyV1(CpSolveBudget);

impl CpSolveBudgetLegacyV1 {
    /// Converts the legacy value to the current typed budget.
    #[must_use]
    pub const fn into_current(self) -> CpSolveBudget {
        self.0
    }
}

impl From<CpSolveBudgetLegacyV1> for CpSolveBudget {
    fn from(value: CpSolveBudgetLegacyV1) -> Self {
        value.into_current()
    }
}

#[derive(Deserialize)]
enum CpSolveBudgetLegacyV1Wire {
    Unbounded,
    AssignmentLimit(NonZeroU64),
    SearchCycleLimit(NonZeroU64),
    TimeLimit(Duration),
}

impl<'de> Deserialize<'de> for CpSolveBudgetLegacyV1 {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Ok(Self(
            match CpSolveBudgetLegacyV1Wire::deserialize(deserializer)? {
                CpSolveBudgetLegacyV1Wire::Unbounded => CpSolveBudget::Unbounded,
                CpSolveBudgetLegacyV1Wire::AssignmentLimit(limit) => {
                    CpSolveBudget::AssignmentLimit(limit)
                }
                CpSolveBudgetLegacyV1Wire::SearchCycleLimit(limit) => {
                    CpSolveBudget::search_cycle_limit(limit)
                }
                CpSolveBudgetLegacyV1Wire::TimeLimit(duration) => {
                    CpSolveBudget::TimeLimit(duration)
                }
            },
        ))
    }
}

impl CpSolveBudget {
    /// Creates an unbounded CP solve budget.
    #[must_use]
    pub const fn unbounded() -> Self {
        Self::Unbounded
    }

    /// Creates an assignment-count budget.
    ///
    /// A value of `0` is treated as unbounded for compatibility with older
    /// tiny-fixture call sites that used `0` as the no-limit sentinel.
    #[must_use]
    pub fn assignment_limit(max_assignments: u64) -> Self {
        NonZeroU64::new(max_assignments).map_or(Self::Unbounded, Self::AssignmentLimit)
    }

    /// Creates a deterministic solver search-cycle budget over both kinds of
    /// cycle together — the single-number contract.
    #[must_use]
    pub const fn search_cycle_limit(max_cycles: NonZeroU64) -> Self {
        Self::SearchCycleLimit(SearchCycleLimits::Total(max_cycles))
    }

    /// Creates a budget that bounds branching and propagation independently.
    ///
    /// This is the shape an experiment needs: holding `branching` fixed while
    /// varying the inference policy keeps the branching budget's meaning
    /// constant, which the single total cannot do.
    #[must_use]
    pub const fn split_search_cycle_limit(branching: NonZeroU64, propagation: NonZeroU64) -> Self {
        Self::SearchCycleLimit(SearchCycleLimits::Split {
            branching,
            propagation,
        })
    }

    /// Returns the search-cycle limits only for that budget family.
    #[must_use]
    pub const fn search_cycle_limits(self) -> Option<SearchCycleLimits> {
        match self {
            Self::SearchCycleLimit(limits) => Some(limits),
            Self::Unbounded | Self::AssignmentLimit(_) | Self::TimeLimit(_) => None,
        }
    }

    /// Returns the single total search-cycle count, when the budget is that
    /// shape. A split budget deliberately returns `None`: it has no one
    /// number, and inventing one is how a limit silently changes meaning.
    #[must_use]
    pub const fn search_cycle_count(self) -> Option<NonZeroU64> {
        match self {
            Self::SearchCycleLimit(limits) => limits.total(),
            Self::Unbounded | Self::AssignmentLimit(_) | Self::TimeLimit(_) => None,
        }
    }

    /// Budget family without requiring downstream extraction matches.
    #[must_use]
    pub const fn kind(self) -> crate::BudgetKind {
        crate::BudgetKind::from_budget(self)
    }

    /// Typed variant value without conflating counts and durations.
    #[must_use]
    pub const fn value(self) -> CpSolveBudgetValue {
        match self {
            Self::Unbounded => CpSolveBudgetValue::Unbounded,
            Self::AssignmentLimit(limit) => CpSolveBudgetValue::Assignments(limit),
            Self::SearchCycleLimit(limits) => CpSolveBudgetValue::SearchCycles(limits),
            Self::TimeLimit(duration) => CpSolveBudgetValue::Time(duration),
        }
    }

    /// Default scope for pool-style requests.
    #[must_use]
    pub const fn scope(self) -> SolveBudgetScope {
        match self {
            Self::SearchCycleLimit(_) => SolveBudgetScope::PerSubsolve,
            Self::Unbounded | Self::AssignmentLimit(_) | Self::TimeLimit(_) => {
                SolveBudgetScope::WholeRequest
            }
        }
    }

    /// Canonical projection for a nested root configuration or evidence envelope.
    #[must_use]
    pub const fn projection(self) -> CpSolveBudgetProjection {
        CpSolveBudgetProjection::from_budget(self)
    }

    /// Creates a wall-clock time budget.
    #[must_use]
    pub const fn time_limit(duration: Duration) -> Self {
        Self::TimeLimit(duration)
    }

    /// Stable evidence label for this budget value.
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Unbounded => "unbounded".to_owned(),
            Self::AssignmentLimit(limit) => format!("assignment-limit:{}", limit.get()),
            Self::SearchCycleLimit(limits) => limits.label(),
            Self::TimeLimit(duration) => format!("time-limit-ms:{}", duration.as_millis()),
        }
    }
}

#[cfg(test)]
mod tests;

/// Budget and deterministic controls for a search run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SearchBudget {
    /// Version of this serialized budget/checkpoint schema.
    pub schema_version: u32,
    /// Seed surfaced in traces for deterministic proof cases.
    pub seed: u64,
    /// Maximum number of runner iterations.
    pub max_iterations: u64,
    /// Optional target score at which the runner may stop.
    pub target_score: Option<EvaluatedScore>,
    /// Optional completed-iteration checkpoint at which the runner stops
    /// early. Scheduling signals (feedback budgets, difficulty pressure)
    /// keep using `max_iterations`, so a checkpointed run is an exact
    /// prefix of the full-horizon run. `None` or values at or above
    /// `max_iterations` run the full horizon.
    #[serde(default)]
    pub checkpoint_iterations: Option<u64>,
}

impl SearchBudget {
    /// Creates an iteration-limited budget.
    #[must_use]
    pub const fn iterations(seed: u64, max_iterations: u64) -> Self {
        Self {
            schema_version: SEARCH_BUDGET_SCHEMA_VERSION,
            seed,
            max_iterations,
            target_score: None,
            checkpoint_iterations: None,
        }
    }

    /// Adds a target score.
    #[must_use]
    pub fn with_target_score(mut self, target_score: EvaluatedScore) -> Self {
        self.target_score = Some(target_score);
        self
    }

    /// Stops the run after this many completed iterations without changing
    /// any horizon-derived scheduling signal.
    #[must_use]
    pub const fn with_checkpoint_iterations(mut self, checkpoint_iterations: u64) -> Self {
        self.checkpoint_iterations = Some(checkpoint_iterations);
        self
    }

    /// Loop bound: the checkpoint when set and below the horizon, otherwise
    /// the full horizon.
    #[must_use]
    pub const fn effective_iteration_bound(&self) -> u64 {
        match self.checkpoint_iterations {
            Some(checkpoint) if checkpoint < self.max_iterations => checkpoint,
            _ => self.max_iterations,
        }
    }
}
