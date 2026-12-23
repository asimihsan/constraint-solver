// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Full-width LNS v2 adapter for the employee scheduling declaration.
//!
//! The modules deliberately follow the developer-facing lifecycle: [`work`]
//! names deterministic phase work, [`problem`] owns evaluation and validation,
//! and [`proposer`] consumes the exact seven-stage proposal chain.

mod evidence;
mod problem;
mod proposer;
mod work;

pub use evidence::{ScheduleEvidenceRecorder, ScheduleRunEvidence};
pub use problem::{
    ScheduleCandidate, ScheduleCell, ScheduleInventory, ScheduleProblem, ScheduleRealizationError,
    ScheduleRequest, ScheduleValidationError,
};
pub use proposer::ScheduleProposer;
/// Explicit name for the unchanged one-cell proposal ablation.
pub use proposer::ScheduleProposer as SingleCellScheduleProposer;
pub use work::{
    BackendPhase, EvaluationPhase, MaterializationPhase, RealizationPhase, RepairConstructionPhase,
    ScheduleAllowance, ScheduleEvaluationAllowance, ScheduleEvaluationUsed, SchedulePhaseFailure,
    SchedulePrecondition, ScheduleSelectionArbitrationUsed, ScheduleSelectionCompositionCause,
    ScheduleSelectionCompositionError, ScheduleUsed, ScheduleValidationAllowance,
    ScheduleValidationUsed, ScheduleWorkSpec, SelectionPhase, ValidationPhase, phase_work_budget,
};
