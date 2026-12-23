// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Operator-selection policy comparison protocol and Tier-A synthetic fixtures.
//!
//! The crate provides the `constraint-solver-operator-policy-comparison/v1`
//! protocol schema, Tier-A parametric fixture generators (node-overlap removal,
//! random Euclidean TSP, and car sequencing), and a comparison engine that
//! runs one deterministic LNS search per fixture-policy-seed tuple and
//! aggregates per-fixture plus macro-average score/runtime reports.
//!
//! Tier B-D corpora use the same [`ComparisonDomain`] contract.

/// Parity on the crate's per-mille scale: the value a ratio takes when the
/// candidate equals its reference.
///
/// Crate-wide rather than aggregation-local because the scale is a protocol
/// convention, not a normalization detail -- [`protocol::ComparisonProtocol`]'s
/// `runtime_regression_per_mille` is validated against this same base.
pub(crate) const PER_MILLE: u64 = 1000;

mod aggregate;
pub mod archetype;
pub mod archetype_priors;
pub mod car_sequencing;
mod dispatch;
mod engine;
mod entity_ids;
mod geomean;
pub mod graphs;
pub mod grid_layout;
mod harness;
pub mod keyspace;
pub mod machine_reassignment;
pub mod mapf;
mod outcomes;
pub mod overlap;
pub mod pdptw;
mod policy_choice;
mod protocol;
mod scoring;
pub mod steel_mill;
mod synthetic;
pub mod tsp;
mod tuning;

pub use archetype::OperatorArchetype;
pub use archetype_priors::ArchetypePriors;
pub use dispatch::{run_dirichlet_ts_fixture_tuning_case, run_fixture_case, run_tuning_case};
pub use engine::{
    ComparisonError, ComparisonReport, ComparisonRunRecord, FixturePolicySummary,
    PolicyMacroSummary, REPORT_SCHEMA, RuntimeRegression, run_protocol, scalar,
};
pub use harness::{
    CaseRunOutcome, ComparisonDomain, HarnessError, OperatorSpec, run_comparison_case,
    run_dirichlet_ts_tuning_case, run_ucb_tuning_case,
};
pub use policy_choice::PolicyChoice;
pub use protocol::{
    ComparisonFixture, ComparisonProtocol, GeneratorKind, PROTOCOL_SCHEMA, PROTOCOL_VERSION,
    ProtocolError, REQUIRED_CONTEXT_MANIFESTS,
};
pub use scoring::{comparison_schema, comparison_score};
pub use synthetic::{
    ADAPTATION_WINDOW, SYNTHETIC_ARM_COUNT, SYNTHETIC_DIAGNOSTICS_SCHEMA, SyntheticRunConfig,
    SyntheticScenario, SyntheticScenarioReport, run_synthetic_scenario,
};
pub use tuning::{
    DIRICHLET_TS_TUNING_TRIAL_SCHEMA, DirichletTsTuningTrialReport, TUNING_TRIAL_SCHEMA,
    UcbTuningFixtureSummary, UcbTuningRunRecord, UcbTuningTrialReport,
    run_dirichlet_ts_tuning_trial, run_ucb_tuning_trial,
};
