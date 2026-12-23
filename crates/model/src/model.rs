// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed public modeling layer and normalized solver-independent IR.
//!
//! This module is the domain-facing entry point above the existing low-level
//! [`crate::CpModel`] and [`crate::CandidateSelectionProblem`] contracts. It
//! validates stable public IDs, provenance, bounded domains, constraints, and
//! soft terms before any backend-specific lowering runs.

mod builder;
mod diagnostic;
mod ir;
mod lowering;
mod lowering_types;
mod maps;
mod numeric;
mod objective;
mod objective_bounds;
pub(crate) mod objective_support;
mod validate;

pub use builder::ModelBuilder;
pub use diagnostic::{ModelDiagnostic, ModelDiagnosticKind, ModelValidationError};
pub use ir::{ChoiceCandidateDecl, ChoiceItemDecl, ConstraintDecl, ModelIr, VariableDecl};
pub use lowering_types::{
    CandidateSelectionLowering, CandidateSelectionLoweringReport, CpLowering, CpLoweringReport,
    LoweringDiagnostic, LoweringDiagnosticKind, LoweringEvidence, LoweringTarget,
    UnsupportedLowering,
};
pub use maps::{
    ModelEntityRef, ModelSourceId, OutputMap, OutputMapEntry, SourceMap, SourceMapEntry,
};
pub use numeric::{
    EncodedMeasurement, NumericEncoding, NumericEncodingConfigError, NumericEncodingError,
    NumericEncodingErrorKind, NumericEncodingEvidence, NumericRoundingMode, NumericScale,
    NumericSignPolicy, NumericTolerance,
};
pub use objective::ObjectiveDecl;
