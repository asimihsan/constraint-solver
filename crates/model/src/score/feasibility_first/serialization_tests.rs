// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Complete feasibility-score causes survive serialization at their owner.

use std::fmt::Debug;

use proptest::prelude::*;
use serde::{Serialize, de::DeserializeOwned};

use crate::score::{ScoreArithmeticError, ScoreLevelId};

use super::{
    FeasibilityFirstProjectionError, QualityLevelError, ScoreValidationError, ViolationCountError,
};

fn assert_round_trip<C>(cause: C)
where
    C: Debug + PartialEq + Serialize + DeserializeOwned,
{
    let value = serde_json::to_value(&cause).expect("complete cause serializes");
    let decoded: C = serde_json::from_value(value).expect("complete cause deserializes");
    assert_eq!(cause, decoded, "every variant and operand survives");
}

proptest! {
    /// Every reported count remains distinguishable after whole-cause transport.
    #[test]
    fn violation_count_cause_preserves_its_operand(violations in any::<usize>()) {
        assert_round_trip(ViolationCountError::TooManyViolations { violations });
    }

    /// A nested model error retains both independently varying arity operands.
    #[test]
    fn projection_cause_preserves_nested_operands(
        expected in any::<usize>(),
        actual in any::<usize>(),
        level_name in any::<String>(),
        key in any::<String>(),
    ) {
        let level_id = ScoreLevelId::from(level_name);
        for cause in [
            ScoreValidationError::EmptySchema,
            ScoreValidationError::EmptySchemaName,
            ScoreValidationError::EmptyLevelId,
            ScoreValidationError::DuplicateLevel { level_id: level_id.clone() },
            ScoreValidationError::ArityMismatch { expected, actual },
            ScoreValidationError::UnknownTermLevel { level_id: level_id.clone() },
            ScoreValidationError::NonCanonicalTermOrder { level_id: level_id.clone() },
            ScoreValidationError::ConflictingTermValues,
        ] {
            assert_round_trip(FeasibilityFirstProjectionError::Invalid(cause));
        }
        for cause in [
            ScoreArithmeticError::TermMultiplicationOverflow { key, level_id: level_id.clone() },
            ScoreArithmeticError::AggregationOverflow { level_id: level_id.clone() },
            ScoreArithmeticError::DeltaOverflow { level_id: level_id.clone() },
            ScoreArithmeticError::ThresholdAdditionOverflow { level_id },
            ScoreArithmeticError::SchemaMismatch,
            ScoreArithmeticError::ThresholdArityMismatch { expected, actual },
        ] {
            assert_round_trip(FeasibilityFirstProjectionError::Invalid(
                ScoreValidationError::Arithmetic(cause),
            ));
        }
    }
}

#[test]
fn every_projection_and_quality_variant_round_trips() {
    assert_round_trip(QualityLevelError::OutOfRange);
    for cause in [
        FeasibilityFirstProjectionError::SchemaShape,
        FeasibilityFirstProjectionError::Quality(QualityLevelError::OutOfRange),
        FeasibilityFirstProjectionError::Invalid(ScoreValidationError::EmptySchema),
    ] {
        assert_round_trip(cause);
    }
}
