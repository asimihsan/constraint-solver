// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shared exact-schema JSON decoding.

use thiserror::Error;

/// Typed rejection from a versioned LNS JSON envelope decoder.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum LnsEnvelopeDecodeError {
    /// JSON did not match the envelope wire shape.
    #[error("invalid {envelope} JSON: {message}")]
    InvalidJson {
        /// Stable envelope name.
        envelope: &'static str,
        /// Serde diagnostic.
        message: String,
    },
    /// The envelope did not carry a valid unsigned schema version.
    #[error("invalid {envelope} schema version: {source}")]
    InvalidSchemaVersion {
        /// Stable envelope name.
        envelope: &'static str,
        /// Typed schema-version failure.
        #[source]
        source: LnsSchemaVersionError,
    },
    /// The envelope belongs to a stale or future schema.
    #[error("unsupported {envelope} schema version {actual}; expected {expected}")]
    UnsupportedVersion {
        /// Stable envelope name.
        envelope: &'static str,
        /// Version implemented by this build.
        expected: u32,
        /// Version supplied by the wire payload.
        actual: u32,
    },
    /// The nested decision stream decoded but failed typed authority validation.
    ///
    /// Keep the source typed all the way to the public boundary.  Turning this
    /// into a `String` here would discard the structured cause and force every
    /// consumer to parse presentation text again.
    #[error("invalid lns-decision-stream authority: {source}")]
    InvalidDecisionStreamAuthority {
        /// Canonical nested stream validation failure.
        #[source]
        source: Box<crate::LnsDecisionStreamError>,
    },
}

/// Typed failure while extracting an exact-schema envelope version.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum LnsSchemaVersionError {
    /// The envelope did not contain a `schema_version` field.
    #[error("schema_version is missing")]
    Missing,
    /// The envelope's `schema_version` was not an unsigned integer.
    #[error("schema_version must be an unsigned integer")]
    NotUnsignedInteger,
    /// The unsigned schema version could not be represented as `u32`.
    #[error("schema_version is outside the u32 range")]
    OutOfRange,
}

pub(in crate::lns) fn decode_exact_schema<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    envelope: &'static str,
    expected: u32,
) -> Result<T, LnsEnvelopeDecodeError> {
    let value = decode_json_value(bytes, envelope)?;
    require_exact_schema(&value, envelope, expected)?;
    decode_json_value_as(value, envelope)
}

pub(in crate::lns) fn decode_json_value(
    bytes: &[u8],
    envelope: &'static str,
) -> Result<serde_json::Value, LnsEnvelopeDecodeError> {
    serde_json::from_slice(bytes).map_err(|error| invalid_json(envelope, error))
}

pub(in crate::lns) fn decode_json_value_as<T: serde::de::DeserializeOwned>(
    value: serde_json::Value,
    envelope: &'static str,
) -> Result<T, LnsEnvelopeDecodeError> {
    serde_json::from_value(value).map_err(|error| invalid_json(envelope, error))
}

pub(in crate::lns) fn require_exact_schema(
    value: &serde_json::Value,
    envelope: &'static str,
    expected: u32,
) -> Result<(), LnsEnvelopeDecodeError> {
    let schema_version =
        value
            .get("schema_version")
            .ok_or(LnsEnvelopeDecodeError::InvalidSchemaVersion {
                envelope,
                source: LnsSchemaVersionError::Missing,
            })?;
    let actual_u64 =
        schema_version
            .as_u64()
            .ok_or(LnsEnvelopeDecodeError::InvalidSchemaVersion {
                envelope,
                source: LnsSchemaVersionError::NotUnsignedInteger,
            })?;
    let actual = match u32::try_from(actual_u64) {
        Ok(version) => version,
        Err(_conversion_error) => {
            return Err(LnsEnvelopeDecodeError::InvalidSchemaVersion {
                envelope,
                source: LnsSchemaVersionError::OutOfRange,
            });
        }
    };
    if actual != expected {
        return Err(LnsEnvelopeDecodeError::UnsupportedVersion {
            envelope,
            expected,
            actual,
        });
    }
    Ok(())
}

fn invalid_json(envelope: &'static str, error: serde_json::Error) -> LnsEnvelopeDecodeError {
    LnsEnvelopeDecodeError::InvalidJson {
        envelope,
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_schema_rejects_missing_schema_version() {
        let error = require_exact_schema(&serde_json::json!({"payload": true}), "test-envelope", 7)
            .expect_err("missing schema version");

        assert_eq!(
            error,
            LnsEnvelopeDecodeError::InvalidSchemaVersion {
                envelope: "test-envelope",
                source: LnsSchemaVersionError::Missing,
            }
        );
    }

    #[test]
    fn exact_schema_rejects_non_integer_schema_version() {
        for version in [
            serde_json::json!("7"),
            serde_json::json!(7.5_f64),
            serde_json::json!(-1_i32),
        ] {
            let error = require_exact_schema(
                &serde_json::json!({"schema_version": version}),
                "test-envelope",
                7,
            )
            .expect_err("non-integer schema version");
            assert!(matches!(
                error,
                LnsEnvelopeDecodeError::InvalidSchemaVersion {
                    envelope: "test-envelope",
                    source: LnsSchemaVersionError::NotUnsignedInteger,
                }
            ));
        }
    }

    #[test]
    fn exact_schema_rejects_schema_version_outside_u32() {
        let error = require_exact_schema(
            &serde_json::json!({"schema_version": u64::from(u32::MAX) + 1}),
            "test-envelope",
            7,
        )
        .expect_err("out-of-range schema version");

        assert!(matches!(
            error,
            LnsEnvelopeDecodeError::InvalidSchemaVersion {
                envelope: "test-envelope",
                source: LnsSchemaVersionError::OutOfRange,
            }
        ));
    }

    #[test]
    fn exact_schema_rejects_stale_schema_version() {
        let error = require_exact_schema(
            &serde_json::json!({"schema_version": 6_i32}),
            "test-envelope",
            7,
        )
        .expect_err("stale schema version");

        assert_eq!(
            error,
            LnsEnvelopeDecodeError::UnsupportedVersion {
                envelope: "test-envelope",
                expected: 7,
                actual: 6,
            }
        );
    }
}
