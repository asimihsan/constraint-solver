// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! API-only proof fixtures for small diagram routing search spaces.

#![allow(
    clippy::expect_used,
    reason = "proof fixtures use static schemas and fail loudly when their contract is invalid"
)]

mod ablation;
mod candidate_solve;
mod cp_repair;
mod domain_oracle;
mod lane;
mod layout_choices;
mod lns;
mod route_path;

pub use ablation::diagram_synthetic_lns_ablation_rows;
pub use cp_repair::{CpRepairProofReport, cp_repair_proof_report};
pub use domain_oracle::{
    DiagramOracleAdapterHooks, DiagramOracleError, DiagramOracleEvidence, DiagramOracleMode,
    DiagramOracleNodeObservation, DiagramOracleRun, DiagramOracleTreeExecution,
    diagram_oracle_tree_bytes, legacy_diagram_run_bytes, run_diagram_oracle,
    run_diagram_oracle_with_hooks,
};
pub use lane::{DiagramFixture, DiagramProofReport, NodeBox, Route, diagram_fixture};
pub use lane::{diagram_proof_report, proof_report};
pub use layout_choices::{
    CandidateChoiceProofReport, LayoutChoiceProofReport, layout_choice_proof_report,
};
pub use lns::lns_proof_report;
pub use route_path::route_path_proof_report;
pub use route_path::{OrthogonalSegment, RoutePathCandidate, RoutePathProofReport};

use constraint_solver_core::{EvaluatedScore, EvaluationStatus, MultiLevelScore, ScoreSchema};
use serde::{Deserialize, Serialize};

fn diagram_score(schema_name: &str, violations: i64, objective: i64) -> EvaluatedScore {
    let schema = ScoreSchema::new(
        format!("example:diagram:{schema_name}"),
        1,
        ["violations", "objective"],
    )
    .expect("diagram score schema is valid");
    MultiLevelScore::from_values(schema, [violations, objective])
        .expect("diagram score matches schema")
        .evaluated(EvaluationStatus::ModelFeasible)
}

/// A two-dimensional integer point used by the synthetic diagram fixture.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// Horizontal coordinate.
    pub x: i64,
    /// Vertical coordinate.
    pub y: i64,
}
