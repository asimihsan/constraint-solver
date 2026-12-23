// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical protocol for the matched selector study.
//!
//! The TOML document is the frozen comparison authority.
//! [`StudyProtocol::load`] includes it, parses it, and validates every
//! cross-field contract. The executable runner names its inputs independently;
//! canonical verification rejects any row that drifts from this authority.

use serde::{Deserialize, Serialize};

#[path = "protocol/validation.rs"]
mod validation;

/// Exact identifier of the frozen matched selector protocol.
pub const PROTOCOL_ID: &str = "destroy-set-selector-study-v1";
/// Protocol schema revision.
pub const PROTOCOL_VERSION: u16 = 1;
/// Checked-in protocol document.
pub const PROTOCOL_DOCUMENT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/benchmarks/destroy-set-selector-study-v1.toml"
));
/// Realized instance/start manifest frozen before comparisons.
pub const FIXTURE_MANIFEST_DOCUMENT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/benchmarks/destroy-set-selector-study-v1-fixtures.json"
));

/// Five selector arms, in canonical comparison order.
pub const ARMS: [&str; 5] = [
    "RandomK",
    "ConflictedK",
    "IncidenceWeighted(floor1)",
    "ConflictWalk",
    "RelatedWalk",
];

/// Comparison hypotheses carried by the protocol.
pub const PREDICTIONS: [&str; 5] = [
    "On the clustered rectangle and n-queens fixtures, compare incidence weighting with conflict-only selection.",
    "Compare incidence weighting with uniform selection across easy and difficult states.",
    "Measure whether a conflict-only walk can improve on uniform selection.",
    "Check whether a related-variable walk differs between sparse clustered fixtures and dense ones.",
    "Compare scheduling quality separately from the number of constraint violations.",
];

/// Parsed and validated study protocol.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StudyProtocol {
    /// Stable protocol identifier.
    pub protocol_id: String,
    /// Protocol schema version.
    pub protocol_version: u16,
    /// Search seeds, exactly 0 through 49.
    pub search_seeds: Vec<u64>,
    /// Sparse Erdős–Rényi instance seeds, exactly 10000 through 10049.
    pub sparse_graph_instance_seeds: Vec<u64>,
    /// Declared n-queens initial-assignment seeds.
    pub nqueens_start_seeds: Vec<u64>,
    /// Scheduling initial-assignment seeds.
    pub scheduling_start_seeds: Vec<u64>,
    /// Named fork used by every search seed.
    pub search_rng_fork: String,
    /// Named fork used to derive declared n-queens starts.
    pub nqueens_start_fork: String,
    /// Named fork used to derive scheduling starts.
    pub scheduling_start_fork: String,
    /// Arms in canonical comparison order.
    pub arms: Vec<String>,
    /// Explicit interpretation of each measured arm.
    pub comparison_unit: String,
    /// Primary endpoint for satisfaction fixtures.
    pub satisfaction_endpoint: SatisfactionEndpoint,
    /// Primary endpoint for scheduling.
    pub scheduling_endpoint: SchedulingEndpoint,
    /// Descriptive equivalence band for paired net advantage.
    pub equivalence: EquivalenceBand,
    /// Evidence ownership and unavailable-measurement boundaries.
    pub evidence: EvidenceBoundaries,
    /// Expected row counts before aggregation.
    pub rows: RowCounts,
    /// Deterministic replay slice.
    pub deterministic_slice: DeterministicSlice,
    /// Fixture matrix, in canonical order.
    pub fixtures: Vec<StudyFixture>,
    /// Comparison hypotheses recorded in the protocol.
    pub predictions: Vec<String>,
}

/// Satisfaction endpoint shared by four fixtures.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SatisfactionEndpoint {
    /// Target attainment takes priority over a missed target.
    pub target_reached_first: bool,
    /// Target iterations use one-based numbers.
    pub target_iteration_indexing: String,
    /// Missed targets are ordered by final best violations.
    pub missed_target_tie_break: String,
    /// Endpoint equality is exact.
    pub tie_rule: String,
}

/// Fixed-budget lexicographic scheduling endpoint.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SchedulingEndpoint {
    /// Ordered score components, most to least important.
    pub score: Vec<String>,
    /// Endpoint equality is exact.
    pub tie_rule: String,
}

/// Descriptive paired-result equivalence band.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EquivalenceBand {
    /// Lower bound in net-advantage thousandths: -100 means -0.10.
    pub lower_net_advantage_thousandths: i16,
    /// Upper bound in net-advantage thousandths: 100 means +0.10.
    pub upper_net_advantage_thousandths: i16,
    /// Whether both endpoints are included.
    pub inclusive: bool,
    /// The band never changes endpoint ordering.
    pub descriptive_only: bool,
}

/// Evidence ownership and explicit limits on study claims.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceBoundaries {
    /// Evaluation count derivation.
    pub evaluations: String,
    /// Pass count derivation.
    pub passes: String,
    /// Probe count derivation.
    pub probes: String,
    /// Exact no-op derivation.
    pub no_ops: String,
    /// Wall time's status in the endpoint.
    pub wall_time: String,
    /// Quantities unavailable from the lifecycle contract.
    pub unavailable_metrics: Vec<String>,
    /// Scheduling-only ablation policy.
    pub ablation_scope: String,
}

/// Expected retained row counts.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RowCounts {
    /// Five fixtures by five arms by 50 search seeds.
    pub comparison_rows: u32,
    /// One scheduling ablation row per search seed.
    pub scheduling_ablation_rows: u32,
    /// Total rows retained before aggregation.
    pub expected_total: u32,
}

/// Fixed deterministic replay slice.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DeterministicSlice {
    /// Search seed retained by the slice.
    pub search_seed: u64,
    /// Matching sparse graph instance seed.
    pub sparse_graph_instance_seed: u64,
    /// Matching n-queens start seed.
    pub nqueens_start_seed: u64,
    /// Matching scheduling start seed.
    pub scheduling_start_seed: u64,
    /// Five fixtures by five arms plus one scheduling ablation.
    pub expected_rows: u32,
}

/// One fixture row in the frozen matrix.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StudyFixture {
    /// Stable fixture identity.
    pub id: String,
    /// Domain family.
    pub family: String,
    /// Concrete generator or named instance.
    pub instance: String,
    /// Variable/order count when applicable.
    pub order: Option<u16>,
    /// Number of colors for coloring fixtures.
    pub colors: Option<u16>,
    /// Erdős–Rényi edge probability in percent.
    pub edge_probability_percent: Option<u8>,
    /// Number of rectangle lanes.
    pub lanes: Option<u8>,
    /// Variables in each rectangle lane.
    pub variables_per_lane: Option<u8>,
    /// Rectangle domain width.
    pub width: Option<u8>,
    /// Rectangle domain height.
    pub height: Option<u8>,
    /// Gap between rectangle clusters.
    pub gap: Option<u8>,
    /// Horizontal stride between lane origins.
    pub stride: Option<u8>,
    /// Required cluster relationship.
    pub separation: Option<String>,
    /// Initial state identity.
    pub start: String,
    /// Named start RNG fork, when random.
    pub start_fork: Option<String>,
    /// Protocol seed namespace used by a random start.
    pub start_seed_source: Option<String>,
    /// Protocol seed namespace used by a random instance.
    pub instance_seed_source: Option<String>,
    /// Fixed destroy size.
    pub destroy_size: u16,
    /// Fixed iteration budget.
    pub budget_iterations: u64,
    /// Acceptance policy identity.
    pub acceptance: String,
    /// Late-acceptance history, when applicable.
    pub late_acceptance_history: Option<u16>,
    /// Zero-violation target for satisfaction fixtures.
    pub target_violations: Option<u16>,
    /// Whether an early target stop is allowed.
    pub early_target: bool,
    /// Stagnation is intentionally absent from every fixture.
    pub stagnation: Option<String>,
}

/// Typed failure at the protocol parse or validation boundary.
#[derive(Debug, Eq, PartialEq)]
pub enum ProtocolError {
    /// The TOML document could not be parsed.
    Parse(String),
    /// A field differs from its frozen value.
    Mismatch {
        /// Field or path being diagnosed.
        field: &'static str,
    },
    /// A duplicate value was retained in a set-like protocol field.
    Duplicate {
        /// Field containing the duplicate.
        field: &'static str,
        /// Repeated value.
        value: String,
    },
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(message) => {
                write!(f, "protocol TOML could not be parsed: {message}")
            }
            Self::Mismatch { field } => write!(f, "{field} differs from frozen protocol"),
            Self::Duplicate { field, value } => {
                write!(f, "{field} contains duplicate value {value}")
            }
        }
    }
}

impl std::error::Error for ProtocolError {}

impl StudyProtocol {
    /// Parses and validates the checked-in protocol authority.
    pub fn load() -> Result<Self, ProtocolError> {
        Self::parse(PROTOCOL_DOCUMENT)
    }

    /// Parses and validates one protocol document.
    pub fn parse(document: &str) -> Result<Self, ProtocolError> {
        let protocol: Self = toml::from_str(document)
            .map_err(|error: toml::de::Error| ProtocolError::Parse(error.to_string()))?;
        protocol.validate()?;
        Ok(protocol)
    }

    /// Validates all frozen protocol identities and cross-field row contracts.
    pub fn validate(&self) -> Result<(), ProtocolError> {
        validation::validate(self)
    }
}
