// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Typed rows, dispositions, and reconnaissance diagnostics.

use serde::{Deserialize, Serialize};
use std::fmt;

use crate::fixtures::rectangles::Position;

use constraint_solver_lns::RngEvidence;

use super::{ProtocolError, TrialBoundaryEvidence, TrialIssueEvidence};

macro_rules! readable_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
        #[serde(transparent)]
        pub struct $name(String);
        impl $name {
            /// Returns the readable identity.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

readable_id!(FixtureId, "Owned readable fixture identity.");
readable_id!(
    DestroySetId,
    "Owned readable canonical destroy-set identity."
);
readable_id!(ProvenanceSource, "Owned readable proposal provenance.");

/// One disjoint repair stream used by a study split.
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "manifest DTO fields are read by the sibling validator"
)]
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RepairStream {
    pub(super) label: String,
    pub(super) seed: u64,
}
#[expect(
    missing_docs,
    reason = "getter names mirror the documented manifest fields"
)]
impl RepairStream {
    /// Human-readable stream namespace.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
    #[must_use]
    pub const fn seed(&self) -> u64 {
        self.seed
    }
}

/// Problem family supported by this mechanics-only experiment.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FixtureFamily {
    /// Exact three-rectangle witness.
    AnchoredThree,
    /// Permutation-encoded n-queens diagnostic.
    PermutationNqueens,
    /// Clustered finite-domain rectangle diagnostic.
    ClusteredRectangles,
}

/// Checked terminal endpoint accepted by this protocol.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AllowedTerminal {
    /// Checked target reached.
    TargetReached,
    /// Complete iteration allowance consumed.
    BudgetExhausted,
}

/// One field that participates in paired endpoint comparison.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckedEndpointField {
    /// Whether the checked target was reached.
    ReachedTarget,
    /// Best checked violation count.
    BestViolations,
    /// Charged iterations.
    Iterations,
}

/// Explicit seven-phase ceiling projected by a family budget constructor.
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "manifest DTO fields are read by the sibling validator"
)]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SevenPhaseCeiling {
    pub(super) selection: u64,
    pub(super) realization: u64,
    pub(super) repair_construction: u64,
    pub(super) backend: u64,
    pub(super) materialization: u64,
    pub(super) evaluation: u64,
    pub(super) validation: u64,
}
#[expect(
    missing_docs,
    reason = "getter names mirror the seven documented phases"
)]
impl SevenPhaseCeiling {
    /// Selection ceiling.
    #[must_use]
    pub const fn selection(self) -> u64 {
        self.selection
    }
    #[must_use]
    pub const fn realization(self) -> u64 {
        self.realization
    }
    #[must_use]
    pub const fn repair_construction(self) -> u64 {
        self.repair_construction
    }
    #[must_use]
    pub const fn backend(self) -> u64 {
        self.backend
    }
    #[must_use]
    pub const fn materialization(self) -> u64 {
        self.materialization
    }
    #[must_use]
    pub const fn evaluation(self) -> u64 {
        self.evaluation
    }
    #[must_use]
    pub const fn validation(self) -> u64 {
        self.validation
    }
}

/// Frozen inputs and checked projection for one family.
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "manifest DTO fields are read by the sibling validator"
)]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FamilyPhaseCeiling {
    pub(super) family: FixtureFamily,
    pub(super) legal_domain_size: usize,
    pub(super) exact_k: usize,
    pub(super) ceiling: SevenPhaseCeiling,
}
#[expect(
    missing_docs,
    reason = "getter names mirror the documented manifest fields"
)]
impl FamilyPhaseCeiling {
    /// Governed fixture family.
    #[must_use]
    pub const fn family(&self) -> FixtureFamily {
        self.family
    }
    #[must_use]
    pub const fn legal_domain_size(&self) -> usize {
        self.legal_domain_size
    }
    #[must_use]
    pub const fn exact_k(&self) -> usize {
        self.exact_k
    }
    #[must_use]
    pub const fn ceiling(&self) -> SevenPhaseCeiling {
        self.ceiling
    }
}

/// Manifest-owned trial and evidence contract.
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "manifest DTO fields are read by the sibling validator"
)]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrialContract {
    pub(super) immediate_identical_replays_per_row: usize,
    pub(super) expected_rows: usize,
    pub(super) checked_target_violations: u32,
    pub(super) allowed_terminals: Vec<AllowedTerminal>,
    pub(super) checked_endpoint_fields: Vec<CheckedEndpointField>,
}
#[expect(
    missing_docs,
    reason = "getter names mirror the documented manifest fields"
)]
impl TrialContract {
    /// Immediate identical replays following each primary row.
    #[must_use]
    pub const fn immediate_identical_replays_per_row(&self) -> usize {
        self.immediate_identical_replays_per_row
    }
    #[must_use]
    pub const fn expected_rows(&self) -> usize {
        self.expected_rows
    }
    #[must_use]
    pub const fn checked_target_violations(&self) -> u32 {
        self.checked_target_violations
    }
    #[must_use]
    pub fn allowed_terminals(&self) -> &[AllowedTerminal] {
        &self.allowed_terminals
    }
    #[must_use]
    pub fn checked_endpoint_fields(&self) -> &[CheckedEndpointField] {
        &self.checked_endpoint_fields
    }
}

/// Which frozen split produced a row.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrialSplit {
    /// Menu-ranking evidence; never estimates signal.
    Selection,
    /// Untouched terminal-gate and signal evidence.
    Confirmation,
}

/// Direct readable root state.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "family", content = "values", rename_all = "kebab-case")]
pub enum ReadableState {
    /// One row per permutation column.
    PermutationNqueens(Vec<u8>),
    /// One integer-plane position per rectangle.
    Rectangles(Vec<Position>),
}

/// Family-independent terminal classification; no run is dropped.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalKind {
    /// First feasible state reached.
    FeasibilityReached,
    /// Checked target reached.
    TargetReached,
    /// Whole iteration ceiling consumed.
    BudgetExhausted,
    /// A named phase allowance stopped execution.
    PhaseWorkExhausted,
    /// Executed work was rejected by accounting.
    PhaseWorkAccountingRejected,
    /// A checked structural contract was violated.
    ContractViolation,
    /// Driver abandoned the run.
    Abandoned,
    /// Stagnation stopped the run.
    Stagnated,
}

impl fmt::Display for TerminalKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::FeasibilityReached => "FeasibilityReached",
            Self::TargetReached => "TargetReached",
            Self::BudgetExhausted => "BudgetExhausted",
            Self::PhaseWorkExhausted => "PhaseWorkExhausted",
            Self::PhaseWorkAccountingRejected => "PhaseWorkAccountingRejected",
            Self::ContractViolation => "ContractViolation",
            Self::Abandoned => "Abandoned",
            Self::Stagnated => "Stagnated",
        })
    }
}

/// Exact used work across the seven named transaction phases.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct WorkVector {
    /// Selection work.
    pub selection: u64,
    /// Realization work.
    pub realization: u64,
    /// Repair construction work.
    pub repair_construction: u64,
    /// Backend work.
    pub backend: u64,
    /// Materialization work.
    pub materialization: u64,
    /// Evaluation work.
    pub evaluation: u64,
    /// Final validation work.
    pub validation: u64,
}

/// One isolated same-root exact-set trial.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TrialRow {
    /// Fixture label.
    pub fixture_id: FixtureId,
    /// Candidate membership label.
    pub set_label: DestroySetId,
    /// Every retained selector/comparator source.
    pub sources: Vec<ProvenanceSource>,
    /// Original proposal orders, auxiliary only.
    pub proposed_orders: Vec<Vec<u32>>,
    /// Legal-domain order passed to repair.
    pub canonical_set: Vec<u32>,
    /// Split authority.
    pub split: TrialSplit,
    /// Repair stream.
    pub stream: RepairStream,
    /// Root observed before isolated execution.
    pub root_before: ReadableState,
    /// Caller-owned root after execution, proving the engine consumed a clone.
    pub root_after: ReadableState,
    /// Engine-owned start and RNG evidence.
    pub boundary: TrialBoundaryEvidence,
    /// Best checked violation count.
    pub best_violations: u32,
    /// Whether the checked target was reached.
    pub reached_target: bool,
    /// Charged iterations.
    pub iterations: u64,
    /// Complete transaction outcome census.
    pub decided: u64,
    /// Charged passes.
    pub passed: u64,
    /// Uncharged exhausted transactions.
    pub exhausted: u64,
    /// Exact used phase work.
    pub work: WorkVector,
    /// Terminal class.
    pub terminal: TerminalKind,
    /// Complete final RNG replay evidence.
    pub rng: RngEvidence,
    /// Typed unavailable, pass, exhaustion, and proposal-stop evidence.
    pub issues: TrialIssueEvidence,
    /// Whether every executed boundary remained checked.
    pub checked: bool,
    /// Whether every decided candidate realized exactly the declared set size.
    pub decided_scopes_exact: bool,
    /// Whether an immediate identical rerun reproduced this row exactly.
    pub replay_confirmed: bool,
}

/// Frozen winner selected before confirmation is opened.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SelectedSet {
    /// Fixture whose menu was ranked.
    pub fixture_id: FixtureId,
    /// Canonical selected membership label.
    pub set_label: DestroySetId,
}

/// Confirmation-only paired diagnostic for a non-witness family.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SecondarySignal {
    /// Fixture label.
    pub fixture_id: FixtureId,
    /// Selected set.
    pub selected_set: DestroySetId,
    /// Deterministic comparator.
    pub comparator_set: DestroySetId,
    /// Confirmation streams where selected was better.
    pub wins: usize,
    /// Exact endpoint ties.
    pub ties: usize,
    /// Confirmation streams where selected was worse.
    pub losses: usize,
}

/// Terminal mechanics-only disposition.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum MechanicsDisposition {
    /// Structural mechanics and exact witness are confirmed.
    MechanicsReady,
    /// Protocol, row coverage, checking, isolation, or replay is invalid.
    MechanicsInvalid,
    /// Mechanics are structurally valid but the frozen witness confirmations miss.
    MechanicsInconclusive,
}

impl fmt::Display for MechanicsDisposition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MechanicsReady => "MechanicsReady",
            Self::MechanicsInvalid => "MechanicsInvalid",
            Self::MechanicsInconclusive => "MechanicsInconclusive",
        })
    }
}

impl fmt::Display for TrialSplit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Selection => "Selection",
            Self::Confirmation => "Confirmation",
        })
    }
}

/// Complete readable reconnaissance result.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ReconnaissanceReport {
    /// Protocol version used.
    pub protocol_version: String,
    /// Frozen selection result per fixture.
    pub selected_sets: Vec<SelectedSet>,
    /// Expected row count after selected-set identities are frozen.
    pub expected_rows: usize,
    /// Every selected and confirmation trial, including failures.
    pub rows: Vec<TrialRow>,
    /// Larger-family confirmation measurements; never a gate.
    pub secondary_signals: Vec<SecondarySignal>,
    /// Mechanics-only terminal result.
    pub disposition: MechanicsDisposition,
}

/// Failure before a complete report exists.
#[derive(Debug, thiserror::Error)]
pub enum ReconnaissanceError {
    /// Protocol failed direct validation.
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    /// A fixture declaration disagrees with its code-owned fixture.
    #[error("fixture {fixture_id} disagrees with its readable root: {detail}")]
    Fixture {
        /// Fixture label.
        fixture_id: FixtureId,
        /// Direct mismatch description.
        detail: String,
    },
    /// Candidate declaration is invalid.
    #[error("fixture {fixture_id} candidate {set_label} is invalid")]
    Candidate {
        /// Fixture label.
        fixture_id: FixtureId,
        /// Candidate label.
        set_label: DestroySetId,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct TrialConfiguration {
    fixture_id: FixtureId,
    set_label: DestroySetId,
    split: TrialSplit,
    stream: RepairStream,
}

impl TrialConfiguration {
    pub(super) fn new(
        fixture_id: FixtureId,
        set_label: DestroySetId,
        split: TrialSplit,
        stream: RepairStream,
    ) -> Self {
        Self {
            fixture_id,
            set_label,
            split,
            stream,
        }
    }
}
