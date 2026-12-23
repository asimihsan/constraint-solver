// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Schema-bound score vectors and diagnostic score terms.

mod delta;
mod feasibility_first;
mod multi_level;

pub use delta::{SCORE_DELTA_SCHEMA_VERSION, ScoreDelta, ScoreDeltaValidationError};
pub use feasibility_first::{
    FEASIBILITY_LEVEL, FeasibilityFirstProjectionError, FeasibilityFirstScore, QualityLevelError,
    QualityValue, ViolationCount, ViolationCountError,
};
pub use multi_level::{
    EvaluatedScore, EvaluationStatus, EvaluationStatusError, MultiLevelScore, MultiLevelScoreTerm,
    ScoreArithmeticError, ScoreComparisonError, ScoreLevelId, ScoreSchema, ScoreSchemaIdentity,
    ScoreValidationError,
};
