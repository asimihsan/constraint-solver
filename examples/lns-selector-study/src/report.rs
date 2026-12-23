// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Versioned per-run rows and their machine-checkable invariants.

use constraint_solver_lns::{Problem, RngEvidence, TerminalCause};
use serde::{Deserialize, Serialize};

use crate::manifest::FixtureInputs;
use crate::protocol::StudyProtocol;
#[path = "report/render.rs"]
mod render;
#[path = "report/validation.rs"]
mod validation;

pub use render::render_report;
use thiserror::Error;
pub use validation::{validate_row, validate_rows};

/// Wire version of one study row.
pub const ROW_SCHEMA_VERSION: u32 = 2;

/// The terminal vocabulary retained in the study artifact.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum StudyTerminal {
    /// The fixed iteration budget was consumed.
    BudgetExhausted,
    /// The proposer proved that it was exhausted.
    ProposerExhausted {
        /// Unspent iterations.
        budget_remaining: u64,
    },
    /// A state without hard violations satisfied the feasibility stop.
    FeasibilityReached {
        /// Unspent iterations.
        budget_remaining: u64,
    },
    /// The declared target was reached.
    TargetReached {
        /// Unspent iterations.
        budget_remaining: u64,
    },
    /// Forbidden by the protocol, retained so conversion is total and
    /// validation can diagnose it without panicking.
    Abandoned {
        /// Unspent iterations.
        budget_remaining: u64,
    },
    /// Forbidden by the protocol, retained so conversion is total.
    Stagnated {
        /// Unspent iterations.
        budget_remaining: u64,
        /// Iterations since the last best.
        since_best: u64,
    },
    /// A producer submission failed the problem-owned structural check.
    ContractViolation,
}

impl<P: Problem> From<&TerminalCause<P>> for StudyTerminal {
    fn from(cause: &TerminalCause<P>) -> Self {
        match cause {
            TerminalCause::BudgetExhausted => Self::BudgetExhausted,
            TerminalCause::PhaseWorkExhausted { budget_remaining } => Self::ProposerExhausted {
                budget_remaining: *budget_remaining,
            },
            TerminalCause::PhaseWorkAccountingRejected { budget_remaining } => {
                Self::ProposerExhausted {
                    budget_remaining: *budget_remaining,
                }
            }
            TerminalCause::FeasibilityReached { budget_remaining } => Self::FeasibilityReached {
                budget_remaining: *budget_remaining,
            },
            TerminalCause::TargetReached { budget_remaining } => Self::TargetReached {
                budget_remaining: *budget_remaining,
            },
            TerminalCause::Abandoned { budget_remaining } => Self::Abandoned {
                budget_remaining: *budget_remaining,
            },
            TerminalCause::Stagnated {
                budget_remaining,
                since_best,
            } => Self::Stagnated {
                budget_remaining: *budget_remaining,
                since_best: *since_best,
            },
            TerminalCause::ContractViolation(_) => Self::ContractViolation,
        }
    }
}

/// One canonical JSONL row, emitted before any aggregate.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RunRow {
    /// Wire version.
    pub schema_version: u32,
    /// Complete parsed protocol authority used by this run.
    pub protocol: StudyProtocol,
    /// Fixture identity.
    pub fixture_id: String,
    /// Generator and version identity.
    pub generator_id: String,
    /// Instance seed, when generated.
    pub instance_seed: Option<u64>,
    /// Start seed, when generated.
    pub start_seed: Option<u64>,
    /// Complete instance declaration and realized starting assignment.
    pub inputs: FixtureInputs,
    /// Search stream seed.
    pub search_seed: u64,
    /// Selector arm.
    pub arm_id: String,
    /// Optional ablation identity.
    pub ablation_id: Option<String>,
    /// Variables requested per destroy.
    pub destroy_size: usize,
    /// Fixed iteration horizon.
    pub budget_iterations: u64,
    /// Acceptance-policy identity.
    pub acceptance_id: String,
    /// Typed terminal.
    pub terminal: StudyTerminal,
    /// Charged iterations at terminal.
    pub terminal_iteration: u64,
    /// First target-reaching iteration, when reached.
    pub target_iteration: Option<u64>,
    /// Start violation count.
    pub initial_violations: u32,
    /// Start quality tuple; empty for satisfaction fixtures.
    pub initial_quality: Vec<u32>,
    /// Best violation count.
    pub best_violations: u32,
    /// Best quality tuple; empty for satisfaction fixtures.
    pub best_quality: Vec<u32>,
    /// Candidate-producing iterations.
    pub decided: u64,
    /// Charged transient passes.
    pub passes: u64,
    /// Evaluations, including the run-start evaluation.
    pub evaluations: u64,
    /// Candidate-menu probes.
    pub probes: u64,
    /// Exact candidate-equals-current proposals.
    pub noops: u64,
    /// Terminal replay point.
    pub rng: RngEvidence,
    /// Driver-owned timing diagnostic; never an endpoint.
    pub wall_time_ns: u128,
}

impl RunRow {
    /// Returns the arm identity used for comparisons and reports.
    #[must_use]
    pub fn arm_label(&self) -> String {
        self.ablation_id.as_ref().map_or_else(
            || self.arm_id.clone(),
            |ablation| format!("{}:{ablation}", self.arm_id),
        )
    }
}

/// A typed row-validation or aggregation failure with stable display text.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
#[non_exhaustive]
pub enum RowError {
    /// The row uses an unsupported wire schema.
    #[error("unsupported row schema version {actual}")]
    UnsupportedSchemaVersion {
        /// Version found in the row.
        actual: u32,
    },
    /// Charged lifecycle counts do not sum to the terminal iteration.
    #[error(
        "terminal iteration {terminal_iteration} differs from decided {decided} plus passes {passes}"
    )]
    IterationArithmetic {
        /// Charged iterations recorded at terminal.
        terminal_iteration: u64,
        /// Candidate-producing iterations.
        decided: u64,
        /// Charged pass iterations.
        passes: u64,
    },
    /// Evaluation count is not run-start plus decided events.
    #[error("evaluations {evaluations} differs from one plus decided {decided}")]
    EvaluationArithmetic {
        /// Recorded evaluations.
        evaluations: u64,
        /// Candidate-producing iterations.
        decided: u64,
    },
    /// More no-ops were recorded than candidate-producing iterations.
    #[error("no-ops {noops} exceed decided iterations {decided}")]
    NoopsExceedDecided {
        /// Recorded no-op candidates.
        noops: u64,
        /// Candidate-producing iterations.
        decided: u64,
    },
    /// A budget-exhausted row did not consume its complete budget.
    #[error(
        "budget-exhausted terminal iteration {terminal_iteration} differs from budget {budget_iterations}"
    )]
    BudgetTerminalArithmetic {
        /// Charged iterations recorded at terminal.
        terminal_iteration: u64,
        /// Frozen iteration budget.
        budget_iterations: u64,
    },
    /// An early terminal's used and remaining budget do not reconstruct its budget.
    #[error(
        "terminal iteration {terminal_iteration} plus remaining {budget_remaining} differs from budget {budget_iterations}"
    )]
    RemainingBudgetArithmetic {
        /// Charged iterations recorded at terminal.
        terminal_iteration: u64,
        /// Unspent budget retained in the terminal.
        budget_remaining: u64,
        /// Frozen iteration budget.
        budget_iterations: u64,
    },
    /// Target evidence is missing or lies after the terminal.
    #[error("row carries target evidence inconsistent with its terminal iteration")]
    InvalidTargetEvidence,
    /// The study protocol forbids this terminal cause.
    #[error("protocol forbids abandonment and stagnation")]
    ForbiddenTerminal,
    /// Two retained rows have the same run key.
    #[error("duplicate row key for fixture {fixture}, seed {search_seed}, arm {arm}")]
    DuplicateRunKey {
        /// Fixture identity.
        fixture: String,
        /// Search seed.
        search_seed: u64,
        /// Arm label, including an ablation suffix.
        arm: String,
    },
    /// The retained row count differs from the protocol.
    #[error("row count {actual} differs from frozen total {expected}")]
    UnexpectedRowCount {
        /// Rows found.
        actual: usize,
        /// Rows required.
        expected: usize,
    },
    /// A row carries a protocol other than the parsed authority.
    #[error("row protocol differs from parsed authority for fixture {fixture}, seed {search_seed}")]
    ProtocolIdentityMismatch {
        /// Fixture identity.
        fixture: String,
        /// Search seed.
        search_seed: u64,
    },
    /// A row search seed is outside the specified range.
    #[error("search seed {search_seed} is outside the protocol for fixture {fixture}")]
    SearchSeedOutsideProtocol {
        /// Fixture identity.
        fixture: String,
        /// Search seed.
        search_seed: u64,
    },
    /// The number of matched fixture/seed cells is wrong.
    #[error("matched cell count {actual} differs from frozen total {expected}")]
    UnexpectedCellCount {
        /// Cells found.
        actual: usize,
        /// Cells required.
        expected: usize,
    },
    /// A cell does not contain its exact specified arm set.
    #[error("matched cell arm set differs from specified protocol for fixture {fixture}")]
    ArmSetMismatch {
        /// Fixture identity.
        fixture: String,
    },
    /// A realized fixture manifest lacks the row's exact structural cell.
    #[error("fixture manifest lacks the declared cell for seed {search_seed} in {fixture}")]
    ManifestSeedMissing {
        /// Fixture identity.
        fixture: String,
        /// Search seed whose structural cell is absent.
        search_seed: u64,
    },
    /// A retained row names a fixture outside the protocol.
    #[error("row names unregistered fixture {fixture}")]
    UnknownFixture {
        /// Fixture identity.
        fixture: String,
    },
    /// A row's fixed inputs differ from its fixture declaration.
    #[error("row differs from specified inputs for fixture {fixture}, seed {search_seed}")]
    FixtureInputMismatch {
        /// Fixture identity.
        fixture: String,
        /// Search seed.
        search_seed: u64,
    },
    /// A generated fixture or start seed is not derived from its search cell.
    #[error("fixture seed derivation differs for {fixture}, search seed {search_seed}")]
    FixtureSeedMismatch {
        /// Fixture identity.
        fixture: String,
        /// Search-cell seed.
        search_seed: u64,
        /// Expected instance-generation seed.
        expected_instance_seed: Option<u64>,
        /// Retained instance-generation seed.
        actual_instance_seed: Option<u64>,
        /// Expected starting-assignment seed.
        expected_start_seed: Option<u64>,
        /// Retained starting-assignment seed.
        actual_start_seed: Option<u64>,
    },
    /// A row's search replay identity is not the runner's exact search stream.
    #[error("search RNG identity differs for {fixture}, search seed {search_seed}")]
    SearchRngMismatch {
        /// Fixture identity.
        fixture: String,
        /// Search-cell seed.
        search_seed: u64,
        /// Expected algorithm, seed, and stream with draw position normalized.
        expected: Box<RngEvidence>,
        /// Retained algorithm, seed, and stream with draw position normalized.
        actual: Box<RngEvidence>,
    },
    /// A retained start score differs from direct evaluation of retained inputs.
    #[error("initial score differs from retained inputs for {fixture}, search seed {search_seed}")]
    InitialScoreMismatch {
        /// Fixture identity.
        fixture: String,
        /// Search-cell seed.
        search_seed: u64,
        /// Recomputed hard-violation count.
        expected_violations: u32,
        /// Retained hard-violation count.
        actual_violations: u32,
        /// Recomputed quality tuple.
        expected_quality: Vec<u32>,
        /// Retained quality tuple.
        actual_quality: Vec<u32>,
    },
    /// A retained production row differs from a fresh deterministic rerun.
    #[error("production replay differs for {fixture}, search seed {search_seed}, arm {arm}")]
    ProductionReplayMismatch {
        /// Fixture identity.
        fixture: String,
        /// Search-cell seed.
        search_seed: u64,
        /// Selector arm label, including any ablation suffix.
        arm: String,
    },
    /// A canonical row's cause and target evidence contradict its fixture policy.
    #[error("terminal evidence contradicts fixture policy for {fixture}, seed {search_seed}")]
    CanonicalTerminalMismatch {
        /// Fixture identity.
        fixture: String,
        /// Search seed.
        search_seed: u64,
    },
    /// Target evidence and the best violation count disagree.
    #[error("target evidence contradicts best violations for {fixture}, seed {search_seed}")]
    TargetScoreMismatch {
        /// Fixture identity.
        fixture: String,
        /// Search seed.
        search_seed: u64,
    },
    /// An aggregation cell contains one arm more than once.
    #[error("duplicate arm {arm} in fixture {fixture}, seed {search_seed}")]
    DuplicateArm {
        /// Fixture identity.
        fixture: String,
        /// Search seed.
        search_seed: u64,
        /// Repeated arm label.
        arm: String,
    },
    /// An aggregation cell has the wrong number of arms.
    #[error("fixture {fixture}, seed {search_seed} has {actual} arms instead of {expected}")]
    UnexpectedArmCount {
        /// Fixture identity.
        fixture: String,
        /// Search seed.
        search_seed: u64,
        /// Arms found.
        actual: usize,
        /// Arms required.
        expected: usize,
    },
    /// An ordered pair lacks the frozen fifty cells.
    #[error("ordered pair {left_arm}/{right_arm} on {fixture} has {actual} cells")]
    UnexpectedPairCellCount {
        /// Fixture identity.
        fixture: String,
        /// Left arm label.
        left_arm: String,
        /// Right arm label.
        right_arm: String,
        /// Paired cells found.
        actual: u32,
    },
    /// Two arms in one cell disagree about frozen inputs.
    #[error("arms in fixture {fixture}, seed {search_seed} do not share frozen inputs")]
    UnmatchedCellInputs {
        /// Fixture identity.
        fixture: String,
        /// Search seed.
        search_seed: u64,
    },
}
