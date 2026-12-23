// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Explicit domain-measurement encoding into portable solver integers.

#![allow(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    clippy::float_arithmetic,
    reason = "this module is the explicit boundary where domains opt into f64-to-i64 measurement encoding"
)]

use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

use crate::{FeatureKey, NumericUnit};

use super::maps::ModelSourceId;

/// Scaling policy applied before rounding a domain measurement.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum NumericScale {
    /// Multiply the raw value by a positive integer.
    Multiplier(NonZeroU64),
    /// Multiply by `numerator / denominator`.
    Ratio {
        /// Positive numerator.
        numerator: NonZeroU64,
        /// Positive denominator.
        denominator: NonZeroU64,
    },
}

impl NumericScale {
    /// Creates a positive multiplier scale.
    pub fn multiplier(value: u64) -> Result<Self, NumericEncodingConfigError> {
        NonZeroU64::new(value)
            .map(Self::Multiplier)
            .ok_or(NumericEncodingConfigError::ZeroScale)
    }

    /// Creates a positive rational scale.
    pub fn ratio(numerator: u64, denominator: u64) -> Result<Self, NumericEncodingConfigError> {
        let scale_numerator =
            NonZeroU64::new(numerator).ok_or(NumericEncodingConfigError::ZeroScale)?;
        let scale_denominator =
            NonZeroU64::new(denominator).ok_or(NumericEncodingConfigError::ZeroDenominator)?;
        Ok(Self::Ratio {
            numerator: scale_numerator,
            denominator: scale_denominator,
        })
    }

    fn factor(self) -> f64 {
        match self {
            Self::Multiplier(value) => value.get() as f64,
            Self::Ratio {
                numerator,
                denominator,
            } => numerator.get() as f64 / denominator.get() as f64,
        }
    }
}

/// Rounding policy used after scaling a measurement.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum NumericRoundingMode {
    /// Require the scaled value to be integral, within optional tolerance.
    Exact,
    /// Round down toward negative infinity.
    Floor,
    /// Round up toward positive infinity.
    Ceiling,
    /// Round toward zero.
    TowardZero,
    /// Round away from zero.
    AwayFromZero,
    /// Round to the nearest integer, with ties to the even integer.
    NearestTiesToEven,
}

/// Sign policy enforced before scaling.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum NumericSignPolicy {
    /// Any finite sign is accepted.
    Any,
    /// Values must be greater than or equal to zero.
    NonNegative,
    /// Values must be strictly greater than zero.
    Positive,
}

impl NumericSignPolicy {
    fn accepts(self, value: f64) -> bool {
        match self {
            Self::Any => true,
            Self::NonNegative => value >= 0.0,
            Self::Positive => value > 0.0,
        }
    }
}

/// Tolerance for an `Exact` scaled value, measured in scaled units.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct NumericTolerance {
    /// Tolerance numerator.
    pub numerator: u64,
    /// Tolerance denominator.
    pub denominator: NonZeroU64,
}

impl NumericTolerance {
    /// Creates a tolerance in scaled units.
    pub fn scaled_units(
        numerator: u64,
        denominator: u64,
    ) -> Result<Self, NumericEncodingConfigError> {
        let tolerance_denominator =
            NonZeroU64::new(denominator).ok_or(NumericEncodingConfigError::ZeroDenominator)?;
        Ok(Self {
            numerator,
            denominator: tolerance_denominator,
        })
    }

    fn as_f64(self) -> f64 {
        self.numerator as f64 / self.denominator.get() as f64
    }
}

/// Configuration errors for impossible numeric encoding policies.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum NumericEncodingConfigError {
    /// A scale numerator or multiplier was zero.
    ZeroScale,
    /// A denominator was zero.
    ZeroDenominator,
}

/// Machine-readable numeric encoding failure kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum NumericEncodingErrorKind {
    /// The input was `NaN` or infinite.
    NonFinite,
    /// The input violated the configured sign policy.
    UnsupportedSign,
    /// Exact encoding would require an unexpected lossy conversion.
    LossyConversion,
    /// The scaled or rounded value cannot fit in `i64`.
    Overflow,
}

/// Deterministic numeric encoding failure.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct NumericEncodingError {
    /// Encoding policy that failed.
    pub encoding: FeatureKey,
    /// Domain source associated with the measurement.
    pub source_id: ModelSourceId,
    /// Machine-readable failure kind.
    pub kind: NumericEncodingErrorKind,
    /// Stable human-readable message.
    pub message: String,
}

impl NumericEncodingError {
    fn new(
        encoding: &FeatureKey,
        source: &ModelSourceId,
        kind: NumericEncodingErrorKind,
        message: impl Into<String>,
    ) -> Self {
        Self {
            encoding: encoding.clone(),
            source_id: source.clone(),
            kind,
            message: message.into(),
        }
    }
}

/// Structured evidence for one successful measurement encoding.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct NumericEncodingEvidence {
    /// Encoding policy that produced this value.
    pub encoding: FeatureKey,
    /// Domain source associated with the measurement.
    pub source_id: ModelSourceId,
    /// Original domain unit.
    pub unit: NumericUnit,
    /// Scale applied before rounding.
    pub scale: NumericScale,
    /// Rounding policy.
    pub rounding: NumericRoundingMode,
    /// Optional exact-mode tolerance.
    pub tolerance: Option<NumericTolerance>,
    /// Encoded portable solver integer.
    pub encoded: i64,
}

/// Encoded measurement plus its structured evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EncodedMeasurement {
    /// Evidence for how the value was produced.
    evidence: NumericEncodingEvidence,
}

impl EncodedMeasurement {
    /// Creates an encoded measurement from already-structured evidence.
    #[must_use]
    pub const fn new(evidence: NumericEncodingEvidence) -> Self {
        Self { evidence }
    }

    /// Encoded portable solver integer.
    #[must_use]
    pub const fn value(&self) -> i64 {
        self.evidence.encoded
    }

    /// Evidence for how the value was produced.
    #[must_use]
    pub const fn evidence(&self) -> &NumericEncodingEvidence {
        &self.evidence
    }

    /// Consumes the measurement and returns its evidence.
    #[must_use]
    pub fn into_evidence(self) -> NumericEncodingEvidence {
        self.evidence
    }
}

/// Domain-owned numeric encoding policy for producing portable solver integers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NumericEncoding {
    /// Stable encoding policy ID.
    pub id: FeatureKey,
    /// Domain unit being encoded.
    pub unit: NumericUnit,
    /// Scale applied before rounding.
    pub scale: NumericScale,
    /// Rounding policy.
    pub rounding: NumericRoundingMode,
    /// Optional exact-mode tolerance.
    pub tolerance: Option<NumericTolerance>,
    /// Sign policy for raw inputs.
    pub sign: NumericSignPolicy,
}

impl NumericEncoding {
    /// Creates a numeric encoding policy.
    #[must_use]
    pub fn new(
        id: impl Into<FeatureKey>,
        unit: impl Into<NumericUnit>,
        scale: NumericScale,
    ) -> Self {
        Self {
            id: id.into(),
            unit: unit.into(),
            scale,
            rounding: NumericRoundingMode::Exact,
            tolerance: None,
            sign: NumericSignPolicy::Any,
        }
    }

    /// Sets the rounding policy.
    #[must_use]
    pub const fn with_rounding(mut self, rounding: NumericRoundingMode) -> Self {
        self.rounding = rounding;
        self
    }

    /// Sets the exact-mode tolerance.
    #[must_use]
    pub const fn with_tolerance(mut self, tolerance: NumericTolerance) -> Self {
        self.tolerance = Some(tolerance);
        self
    }

    /// Sets the sign policy.
    #[must_use]
    pub const fn with_sign_policy(mut self, sign: NumericSignPolicy) -> Self {
        self.sign = sign;
        self
    }

    /// Encodes a finite domain measurement.
    pub fn encode_f64(
        &self,
        source_id: impl Into<ModelSourceId>,
        value: f64,
    ) -> Result<EncodedMeasurement, NumericEncodingError> {
        let source_id_value = source_id.into();
        if !value.is_finite() {
            return Err(self.error(
                &source_id_value,
                NumericEncodingErrorKind::NonFinite,
                "numeric measurement is not finite",
            ));
        }
        if !self.sign.accepts(value) {
            return Err(self.error(
                &source_id_value,
                NumericEncodingErrorKind::UnsupportedSign,
                "numeric measurement violates the configured sign policy",
            ));
        }
        let scaled = value * self.scale.factor();
        if !scaled.is_finite() {
            return Err(self.error(
                &source_id_value,
                NumericEncodingErrorKind::Overflow,
                "scaled numeric measurement is not finite",
            ));
        }
        let rounded = self.round_f64(&source_id_value, scaled)?;
        let encoded = self.float_integer_to_i64(&source_id_value, rounded)?;
        Ok(self.measurement(source_id_value, encoded))
    }

    fn measurement(&self, source: ModelSourceId, encoded: i64) -> EncodedMeasurement {
        EncodedMeasurement::new(NumericEncodingEvidence {
            encoding: self.id.clone(),
            source_id: source,
            unit: self.unit.clone(),
            scale: self.scale,
            rounding: self.rounding,
            tolerance: self.tolerance,
            encoded,
        })
    }

    fn round_f64(&self, source: &ModelSourceId, scaled: f64) -> Result<f64, NumericEncodingError> {
        let rounded = match self.rounding {
            NumericRoundingMode::Exact => {
                let nearest = scaled.round_ties_even();
                let tolerance = self.tolerance.map_or(0.0_f64, NumericTolerance::as_f64);
                if (scaled - nearest).abs() > tolerance {
                    return Err(self.error(
                        source,
                        NumericEncodingErrorKind::LossyConversion,
                        "exact numeric encoding would lose fractional scaled units",
                    ));
                }
                nearest
            }
            NumericRoundingMode::Floor => scaled.floor(),
            NumericRoundingMode::Ceiling => scaled.ceil(),
            NumericRoundingMode::TowardZero => scaled.trunc(),
            NumericRoundingMode::AwayFromZero => {
                if scaled.is_sign_negative() {
                    scaled.floor()
                } else {
                    scaled.ceil()
                }
            }
            NumericRoundingMode::NearestTiesToEven => scaled.round_ties_even(),
        };
        if rounded.is_finite() {
            Ok(rounded)
        } else {
            Err(self.error(
                source,
                NumericEncodingErrorKind::Overflow,
                "rounded numeric measurement is not finite",
            ))
        }
    }

    fn float_integer_to_i64(
        &self,
        source: &ModelSourceId,
        rounded: f64,
    ) -> Result<i64, NumericEncodingError> {
        format!("{rounded:.0}").parse::<i64>().map_err(|_error| {
            self.error(
                source,
                NumericEncodingErrorKind::Overflow,
                "encoded numeric measurement is outside i64 range",
            )
        })
    }

    fn error(
        &self,
        source: &ModelSourceId,
        kind: NumericEncodingErrorKind,
        message: impl Into<String>,
    ) -> NumericEncodingError {
        NumericEncodingError::new(&self.id, source, kind, message)
    }
}
