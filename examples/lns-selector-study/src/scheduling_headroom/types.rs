// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Readable, lossless rows for the Scheduling headroom gate.

use std::fmt;

use constraint_solver_lns::RngEvidence;
use serde::{Deserialize, Serialize};

#[path = "types/diagnostic.rs"]
mod diagnostic;
pub use diagnostic::ValidationDiagnostic;

macro_rules! readable_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// Creates a readable identity. Structural validation rejects an empty value.
            #[must_use]
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            /// Returns the readable identity.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self::new(value)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

readable_id!(
    LineageId,
    "Whole-instance training or held-out lineage identity."
);
readable_id!(
    InstanceId,
    "Readable generated scheduling instance identity."
);
readable_id!(GroupId, "Readable root and exact-k group identity.");
readable_id!(RootId, "Readable isolated starting-root identity.");
readable_id!(SetId, "Readable exact-k candidate-set identity.");
readable_id!(StreamLabel, "Readable deterministic stream identity.");

/// Whole-instance split; no trace or seed row may cross this boundary.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Split {
    /// Instances used for the headroom analysis.
    Training,
    /// Unopened instances reserved for validation.
    Validation,
    /// Unopened instances reserved for final testing.
    Test,
}

/// Whether a candidate is the learned proposal, a fixed comparator, or another menu member.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SetRole {
    /// Candidate produced by the selector under evaluation.
    Proposed,
    /// Current deterministic comparator eligible for the baseline.
    DeterministicComparator,
    /// Menu member retained for selection ranking only.
    Other,
}

/// Selection or untouched confirmation row.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrialSplit {
    /// The stream used to rank candidate sets.
    Selection,
    /// An untouched stream used only for confirmation.
    Confirmation,
}

impl fmt::Display for TrialSplit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Selection => "selection",
            Self::Confirmation => "confirmation",
        })
    }
}

/// The two independent stream pools frozen by the protocol.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StreamRole {
    /// Stream used for selection evidence.
    Selection,
    /// Stream not exposed during selection.
    Confirmation,
    /// Named stream reserved for deterministic bootstrap analysis.
    Analysis,
}

/// One complete group key used in every row and analysis result.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GroupKey {
    /// Training/held-out lineage.
    pub lineage: LineageId,
    /// Whole-instance identity.
    pub instance: InstanceId,
    /// Exact root and k group.
    pub group: GroupId,
}

/// One frozen stream declaration and its role.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StreamSpec {
    /// Readable stream label.
    pub label: StreamLabel,
    /// Caller-owned deterministic seed.
    pub seed: u64,
    /// Stream pool.
    pub role: StreamRole,
}

/// Complete key for a retained row; duplicate keys are invalid.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrialKey {
    /// Root and instance group.
    pub group: GroupKey,
    /// Exact-k candidate set.
    pub set: SetId,
    /// Selection or confirmation split.
    pub split: TrialSplit,
    /// Stream that produced this row.
    pub stream: StreamLabel,
}

/// Terminal shape observed by the runner.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalKind {
    /// The repaired state satisfies all hard constraints.
    Feasible,
    /// The budget ended before a feasible state was found.
    BudgetExhausted,
    /// The repair transaction violated a checked contract.
    ContractViolation,
}

/// Engine-reported endpoint values, retained beside independent checker values.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EngineOutcome {
    /// Engine feasibility result.
    pub feasible: bool,
    /// Engine objective, lower is better.
    pub objective: u64,
    /// Engine hard-constraint violation count.
    pub violations: u64,
    /// Charged repair iterations.
    pub iterations: u64,
    /// Terminal endpoint.
    pub terminal: TerminalKind,
}

/// Independent checker output; no engine-derived loss is accepted as authority.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckerEvidence {
    /// Independently recomputed feasibility.
    pub feasible: bool,
    /// Independently recomputed objective.
    pub objective: u64,
    /// Independently recomputed hard-constraint violations.
    pub violations: u64,
    /// Checker ran against the complete assignment and instance.
    pub complete: bool,
    /// Checker agrees with the engine endpoint fields.
    pub agrees_with_engine: bool,
}

/// Exact charged work across the named transaction phases.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkEvidence {
    /// Selection work.
    pub selection: u64,
    /// Realization work.
    pub realization: u64,
    /// Repair-construction work.
    pub repair_construction: u64,
    /// Sequential backend work.
    pub backend: u64,
    /// Candidate materialization work.
    pub materialization: u64,
    /// Objective evaluation work.
    pub evaluation: u64,
    /// Independent final validation work.
    pub validation: u64,
}

/// One exact-k scheduling repair row, retained even when invalid or inconclusive.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrialRow {
    /// Complete row identity.
    pub key: TrialKey,
    /// Readable root consumed by this isolated trial.
    pub root: RootId,
    /// Exact cardinality requested by the group.
    pub exact_k: usize,
    /// Set category used by selection and comparator analysis.
    pub set_role: SetRole,
    /// Rank emitted by the selection scorer; absent on confirmation rows.
    pub selection_rank: Option<u32>,
    /// Canonical employee-major/day-minor membership order.
    pub canonical_members: Vec<u32>,
    /// Engine endpoint.
    pub engine: EngineOutcome,
    /// Independent checker endpoint.
    pub checker: CheckerEvidence,
    /// Charged phase work.
    pub work: WorkEvidence,
    /// Terminal RNG replay evidence.
    pub rng: RngEvidence,
    /// Immediate rerun produced identical endpoint and RNG evidence.
    pub replay_confirmed: bool,
    /// Caller-owned root remained unchanged after the isolated trial.
    pub root_unchanged: bool,
    /// Every selected member was realized exactly once in canonical order.
    pub canonical_repair_order: bool,
}

/// Group-level paired improvement against its best deterministic comparator.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GroupResult {
    /// Group being compared.
    pub group: GroupKey,
    /// Set selected using selection-only rows.
    pub selected_set: SetId,
    /// Best deterministic comparator on untouched confirmation streams.
    pub comparator_set: SetId,
    /// Best set of any role on untouched confirmation streams.
    pub best_confirmed_set: SetId,
    /// Confirmed selected loss, summed over confirmation streams.
    pub selected_loss: u128,
    /// Confirmed comparator loss, summed over confirmation streams.
    pub comparator_loss: u128,
    /// Confirmed loss of the best menu member, summed over confirmation streams.
    pub best_confirmed_loss: u128,
    /// Selected loss minus the best confirmed-menu loss.
    pub selected_regret: i128,
    /// Integer basis-point improvement; positive means selected is better.
    pub improvement_basis_points: i64,
    /// Whether the improvement meets the configured per-group threshold.
    pub threshold_met: bool,
}

/// Classification priority used by the analysis.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Classification {
    /// A structural, checker, stream, or coverage contract failed.
    Invalid,
    /// Evidence is valid but cannot answer the headroom question.
    Inconclusive,
    /// Valid complete evidence does not meet the specified threshold.
    NoHeadroom,
    /// Valid complete evidence meets both the group and confidence thresholds.
    Headroom,
}

impl fmt::Display for Classification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Invalid => "SchedulingRepairInvalid",
            Self::Inconclusive => "SchedulingHeadroomInconclusive",
            Self::NoHeadroom => "NoSchedulingHeadroom",
            Self::Headroom => "SchedulingHeadroom",
        })
    }
}

/// Analysis output, including enough evidence to audit the classification.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AnalysisReport {
    /// Final priority-ordered classification.
    pub classification: Classification,
    /// Generator size labels represented by the analyzed training groups.
    pub evaluated_family_sizes: Vec<u32>,
    /// Every successfully analyzed training group.
    pub groups: Vec<GroupResult>,
    /// Number of groups meeting the configured threshold.
    pub threshold_groups: usize,
    /// Deterministic bootstrap lower confidence bound in basis points.
    pub bootstrap_lower_bound_basis_points: Option<i64>,
    /// Number of bootstrap resamples used.
    pub bootstrap_resamples: usize,
    /// Named analysis stream used for bootstrap.
    pub bootstrap_stream: StreamLabel,
    /// Terminal replay evidence for the deterministic bootstrap stream.
    pub bootstrap_rng: Option<RngEvidence>,
    /// Structural reasons when classification is invalid or inconclusive.
    pub diagnostics: Vec<ValidationDiagnostic>,
}
