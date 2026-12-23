// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic scheduling and per-transaction phase work.
//!
//! Iteration scheduling and phase work are deliberately different authorities:
//! an iteration grant can pause only between transactions, while phase
//! allowances constrain deterministic work inside a transaction.
//!
//! # The seven phases
//!
//! 1. **Selection** scans the legal menu and chooses one requested action.
//! 2. **Realization** expands that request to its dependency-closed repair
//!    scope.
//! 3. **Repair construction** builds the backend request or repair model.
//! 4. **Backend** runs the deterministic solver or candidate generator.
//! 5. **Materialization** constructs the submitted state and its ordered
//!    before/after changes.
//! 6. **Evaluation** computes the one authoritative candidate evaluation.
//! 7. **Validation** checks the evaluated domain output before any acceptance
//!    decision or installation.
//!
//! Initial-state evaluation is run setup, not transaction evaluation work.
//! Capability, inventory, and submitted-state agreement checks are unmetered
//! protocol safety checks, not phases retrofitted around methods.
//! Wall time and allocator/profiler measurements are diagnostics, never work
//! authority.
//!
//! # Intended developer experience
//!
//! A problem chooses a [`WorkSpec`] whose phase components describe useful
//! domain work directly; structured components need not be scalarized. A caller
//! supplies [`PhaseWorkBudgetComponents`] with named fields, so same-typed
//! limits cannot be silently transposed. Normal proposal code owns the staged
//! proposal values and passes typed used-work values to their consuming stage
//! methods. The engine keeps the stage-specific, non-cloneable
//! [`PhaseWorkPermit`] private; proposal code never receives or assembles raw
//! permits or receipts.
//!
//! Selection portfolios use [`SelectionSpec`]. Its distinct
//! `ArbitrationUsed` associated type represents menu arbitration separately
//! from the selected member's `Used` value. Composition returns the mandatory
//! operand-bearing [`SelectionCompositionError`], preserving arbitration,
//! member work, and a typed cause on failure. This prevents structured phase
//! starts from being double-counted; a singleton portfolio uses zero
//! arbitration work and preserves the member's one start.
//!
//! [`PhaseWork::decode_completed`], [`PhaseWork::decode_passed`],
//! [`PhaseWork::decode_failed`],
//! [`PhaseWork::decode_unavailable`], and
//! [`PhaseWorkVector::try_from_components`] are the explicit checked-decoder
//! path for retained evidence. [`CheckedPhaseWorkReplay`] is shared by live
//! execution and strict decoding, preserving the last valid remaining vector
//! on malformed or over-budget evidence.

#[path = "work/accounting.rs"]
mod accounting;
mod iteration;
#[doc(hidden)]
pub mod phase;

/// Private run occurrence borrowed by each live phase permit.
pub(crate) struct WorkPermitBinding;

pub use iteration::{IterationBudget, IterationGrant};
pub use phase::{
    BackendSlot, CheckedPhaseWorkReplay, CountedBackend, CountedEvaluation, CountedMaterialization,
    CountedPrecondition, CountedRealization, CountedRepairConstruction, CountedSelection,
    CountedSelectionArbitration, CountedSelectionCompositionCause,
    CountedSelectionCompositionError, CountedValidation, CountedWork, CountedWorkError,
    CountedWorkSpec, EvaluationSlot, ExecutionDisposition, MaterializationSlot,
    PhaseAccountingError, PhaseAllowanceExceeded, PhaseFailure, PhaseFailureCode, PhaseKind,
    PhasePermitSpec, PhaseSlot, PhaseSpec, PhaseStopClass, PhaseUnavailableCause, PhaseWork,
    PhaseWorkBudget, PhaseWorkBudgetComponents, PhaseWorkComponents, PhaseWorkOutcome,
    PhaseWorkRemaining, PhaseWorkVector, ProtocolRejection, RealizationSlot,
    RepairConstructionSlot, SelectionCompositionError, SelectionCompositionResult, SelectionSlot,
    SelectionSpec, SelectionWorkSpec, ValidationSlot, WorkAccountingError, WorkPhaseReport,
    WorkSpec, WorkVectorStructureError, checked_phase_allowance,
};

pub(crate) use phase::{
    BackendStage, BackendTransition, EvaluationStage, EvaluationTransition,
    LiveAccountingRejectionEvidence, LivePhaseStop, MaterializationStage,
    MaterializationTransition, RealizationStage, RealizationTransition, RepairConstructionStage,
    RepairConstructionTransition, SelectionStage, SelectionStart, SelectionTransition,
    ValidationTransition, start,
};
