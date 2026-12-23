// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Compact identity of a generic operator visit and its parent.

use serde::{Deserialize, Serialize};

use super::LnsStepDecisionIdentity;
use crate::{RepairAssignmentFingerprint, RepairCandidateId};

/// Selection mode that caused a neighborhood operator invocation.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorSelectionVisitKind {
    /// Ordinary live selector decision.
    Selected,
    /// Pure exploration portfolio sweep.
    Sweep,
}

/// Exact occurrence within one ordinary selection or exploration sweep.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct OperatorSelectionVisitOccurrence {
    /// Selection mode.
    pub kind: OperatorSelectionVisitKind,
    /// Solver-owned occurrence of this selection or sweep decision.
    pub selection_ordinal: u64,
    /// Sweep round, present only for [`OperatorSelectionVisitKind::Sweep`].
    pub sweep_round: Option<u64>,
    /// Stable record index in portfolio registration order.
    pub record_index: u64,
}

/// Exact candidate occurrence presented to a proposal refiner.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct PreRefinementCandidateOccurrence {
    /// Backend-neutral source candidate identity.
    pub source_candidate_id: RepairCandidateId,
    /// Backend-supplied deterministic pool rank.
    pub source_pool_rank: u64,
    /// Scoped source-assignment fingerprint.
    pub source_assignment_fingerprint: RepairAssignmentFingerprint,
    /// Prior typed refinement steps, from root to immediate parent.
    pub refinement_path: Vec<RefinementPathStep>,
}

/// Compact, nonrecursive step in a candidate's refinement ancestry.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct RefinementPathStep {
    /// Zero-based configured refiner slot.
    pub schedule_slot: u64,
    /// Parent-local visit ordinal that invoked the refiner.
    pub visit_ordinal: u64,
    /// Zero-based normalized child ordinal returned by that visit.
    pub child_ordinal: u64,
}

/// Compact, nonrecursive identity of a visit's typed parent.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OperatorVisitParentId {
    /// Run-root configured pre-LNS slot.
    PreLns {
        /// Stable configured operator identity.
        operator_id: String,
        /// Ordinal among enabled semantic visits, independent of disabled slots.
        semantic_ordinal: u64,
    },
    /// Exact LNS step and selector-record occurrence.
    Neighborhood {
        /// Owning LNS step.
        step: LnsStepDecisionIdentity,
        /// Exact portfolio occurrence.
        occurrence: OperatorSelectionVisitOccurrence,
    },
    /// Exact source candidate and configured refinement slot.
    ProposalRefinement {
        /// Exact input occurrence.
        candidate: PreRefinementCandidateOccurrence,
        /// Zero-based configured slot.
        schedule_slot: u64,
    },
}

/// Parent-qualified solver-owned visit identity.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct OperatorVisitId {
    /// Caller-owned run identity.
    pub run_id: String,
    /// Compact typed parent identity.
    pub parent: OperatorVisitParentId,
    /// Gap-free ordinal within the parent.
    pub parent_visit_ordinal: u64,
}
