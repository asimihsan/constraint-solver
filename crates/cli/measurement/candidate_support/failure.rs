// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Cold measurement failures; no production diagnostic framework.
#![allow(
    clippy::redundant_pub_crate,
    clippy::field_scoped_visibility_modifiers,
    reason = "Private sibling DTO owners must not become an external API"
)]
use super::super::candidate_fixtures::FixtureFailure;
use super::memory::Heap;
use super::protocol::{Config, Phase, SelectorReason, Status};
use serde::{Serialize, Serializer, ser::SerializeStruct as _};
use std::{
    fs::File,
    io::{ErrorKind, Write as _},
    path::{Path, PathBuf},
};
macro_rules! native_kinds {
    ($($kind:ident),* $(,)?) => {
        #[derive(Debug, Eq, PartialEq, Serialize)]
        enum NativeKind { $($kind,)* UnsupportedKind }
        impl From<ErrorKind> for NativeKind {
            fn from(kind: ErrorKind) -> Self {
                match kind { $(ErrorKind::$kind => Self::$kind,)* _ => Self::UnsupportedKind }
            }
        }
    };
}
native_kinds!(
    NotFound,
    PermissionDenied,
    ConnectionRefused,
    ConnectionReset,
    ConnectionAborted,
    NotConnected,
    AddrInUse,
    AddrNotAvailable,
    BrokenPipe,
    AlreadyExists,
    WouldBlock,
    InvalidInput,
    InvalidData,
    TimedOut,
    WriteZero,
    Interrupted,
    Unsupported,
    UnexpectedEof,
    OutOfMemory,
    Other
);

#[derive(Debug)]
pub(crate) struct NativeIo {
    pub(crate) operation: &'static str,
    pub(crate) path: PathBuf,
    pub(crate) cause: std::io::Error,
}
impl Serialize for NativeIo {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let kind = NativeKind::from(self.cause.kind());
        let mut record = serializer.serialize_struct("NativeIo", 5)?;
        record.serialize_field("operation", &self.operation)?;
        record.serialize_field("path", &self.path)?;
        record.serialize_field("kind", &kind)?;
        record.serialize_field("raw_os_error", &self.cause.raw_os_error())?;
        record.serialize_field(
            "unsupported_kind_presentation",
            &(kind == NativeKind::UnsupportedKind).then(|| format!("{:?}", self.cause.kind())),
        )?;
        record.end()
    }
}
impl std::fmt::Display for NativeIo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} {}: {}",
            self.operation,
            self.path.display(),
            self.cause
        )
    }
}
impl std::error::Error for NativeIo {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
pub(super) fn io(operation: &'static str, path: &Path, cause: std::io::Error) -> Failure {
    let supported = NativeKind::from(cause.kind()) != NativeKind::UnsupportedKind;
    let native = NativeIo {
        operation,
        path: path.to_owned(),
        cause,
    };
    if supported {
        Failure::Io(native)
    } else {
        Failure::UnsupportedIo(native)
    }
}

#[derive(Debug)]
pub(crate) struct JsonCause {
    pub(crate) operation: &'static str,
    pub(crate) path: PathBuf,
    pub(crate) cause: serde_json::Error,
    pub(crate) input: Vec<u8>,
}
impl Serialize for JsonCause {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        enum Category {
            Io,
            Syntax,
            Data,
            Eof,
        }
        let mut record = serializer.serialize_struct("JsonCause", 7)?;
        record.serialize_field("operation", &self.operation)?;
        record.serialize_field("path", &self.path)?;
        record.serialize_field(
            "line",
            &u64::try_from(self.cause.line()).map_err(serde::ser::Error::custom)?,
        )?;
        record.serialize_field(
            "column",
            &u64::try_from(self.cause.column()).map_err(serde::ser::Error::custom)?,
        )?;
        let category = match self.cause.classify() {
            serde_json::error::Category::Io => Category::Io,
            serde_json::error::Category::Syntax => Category::Syntax,
            serde_json::error::Category::Data => Category::Data,
            serde_json::error::Category::Eof => Category::Eof,
        };
        record.serialize_field("category", &category)?;
        record.serialize_field("input", &self.input)?;
        record.serialize_field("io_kind", &self.cause.io_error_kind().map(NativeKind::from))?;
        record.end()
    }
}
impl std::fmt::Display for JsonCause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} {}: {}",
            self.operation,
            self.path.display(),
            self.cause
        )
    }
}
impl std::error::Error for JsonCause {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

// Foreign std errors cannot derive serde. This cold wire edge computes their
// complete Debug/Display views from the retained original; raw operands remain
// on ProcCause. These strings never classify acceptance or replace live causes.
fn foreign_wire<Error: std::error::Error, S: Serializer>(
    cause: &Error,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let mut record = serializer.serialize_struct("ForeignError", 2)?;
    record.serialize_field("debug_presentation", &format!("{cause:?}"))?;
    record.serialize_field("presentation", &cause.to_string())?;
    record.end()
}
#[derive(Debug, Serialize)]
pub(crate) struct ParseCause {
    #[serde(serialize_with = "foreign_wire")]
    pub(crate) cause: std::num::ParseIntError,
}
impl std::fmt::Display for ParseCause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.cause, f)
    }
}
impl std::error::Error for ParseCause {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
#[derive(Debug, Serialize)]
pub(crate) struct Utf8Cause {
    #[serde(serialize_with = "foreign_wire")]
    pub(crate) cause: std::str::Utf8Error,
}
impl std::fmt::Display for Utf8Cause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.cause, f)
    }
}
impl std::error::Error for Utf8Cause {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

#[derive(Debug, Serialize)]
pub(crate) enum ProcReason {
    Missing,
    Duplicate,
    InvalidUtf8(Utf8Cause),
    MissingValue,
    InvalidInteger(ParseCause),
    WrongUnit,
    ExtraToken,
    Capacity { maximum: u64, observed: u64 },
}
#[derive(Debug, Serialize)]
pub(crate) enum ArtifactReason {
    Existing,
    MissingVersion,
    MissingPoints,
    NotObject,
}
#[derive(Debug, Serialize)]
pub(crate) struct ProcCause {
    pub(crate) path: PathBuf,
    pub(crate) field: &'static str,
    pub(crate) raw_line: Vec<u8>,
    pub(crate) raw_value: Vec<u8>,
    pub(crate) expected_unit: &'static str,
    pub(crate) actual_unit: Option<Vec<u8>>,
    pub(crate) reason: ProcReason,
}
#[derive(Clone, Copy, Debug, Serialize)]
pub(crate) struct HeapDifference {
    pub(crate) before: Heap,
    pub(crate) after: Heap,
}
#[derive(Debug, Serialize)]
pub(crate) enum Failure {
    Fixture(Box<FixtureFailure>),
    Selector {
        argv: Vec<String>,
        reason: Box<SelectorReason>,
    },
    Io(NativeIo),
    UnsupportedIo(NativeIo),
    Json(JsonCause),
    Metric {
        metric: &'static str,
        observed: u128,
        maximum: u64,
    },
    Proc(Box<ProcCause>),
    Artifact {
        path: PathBuf,
        reason: ArtifactReason,
        actual: Option<serde_json::Value>,
    },
    ObserverAllocated(Box<HeapDifference>),
    Protocol {
        phase: Phase,
        expected_capacity: u64,
        actual_count: u64,
    },
    Unsupported {
        platform: &'static str,
        capability: &'static str,
    },
}
impl From<FixtureFailure> for Failure {
    fn from(cause: FixtureFailure) -> Self {
        Self::Fixture(Box::new(cause))
    }
}
impl From<constraint_solver_core::CandidateSelectionValidationError> for Failure {
    fn from(cause: constraint_solver_core::CandidateSelectionValidationError) -> Self {
        Self::Fixture(Box::new(FixtureFailure::Validation(Box::new(cause))))
    }
}
#[expect(
    clippy::as_conversions,
    reason = "usize to u128 widens every supported native address width; only the u64 metric conversion is fallible"
)]
pub(super) fn number(value: usize, metric: &'static str) -> Result<u64, Failure> {
    u64::try_from(value).map_err(|_error| Failure::Metric {
        metric,
        observed: value as u128,
        maximum: u64::MAX,
    })
}

impl Failure {
    pub(crate) fn abort(self, config: &Config) -> ! {
        #[derive(Serialize)]
        struct Rejected<'identity> {
            status: Status,
            identity: &'identity Config,
            phase: Option<Phase>,
            cause: Failure,
        }
        let status = match self {
            Self::Unsupported { .. } | Self::UnsupportedIo(_) => Status::Unavailable,
            Self::Fixture(_)
            | Self::Selector { .. }
            | Self::Io(_)
            | Self::Json(_)
            | Self::Metric { .. }
            | Self::Proc(_)
            | Self::Artifact { .. }
            | Self::ObserverAllocated(_)
            | Self::Protocol { .. } => Status::Failure,
        };
        super::abort(
            &Rejected {
                status,
                identity: config,
                phase: None,
                cause: self,
            },
            &config.row,
        )
    }
}

pub(super) fn write_json(
    output: &mut File,
    path: &std::path::Path,
    value: &impl Serialize,
) -> Result<(), Failure> {
    // Separate serde from native IO, retaining each original cause rather
    // than asking serde_json to wrap and hide a writer's native error.
    let bytes = serde_json::to_vec(value).map_err(|cause| {
        Failure::Json(JsonCause {
            operation: "encode-record",
            path: path.to_owned(),
            cause,
            input: Vec::new(),
        })
    })?;
    output
        .write_all(&bytes)
        .map_err(|cause| io("write-record", path, cause))?;
    output
        .flush()
        .map_err(|cause| io("flush-record", path, cause))
}
pub(super) fn validate_dhat(path: &std::path::Path) -> Result<(), Failure> {
    let bytes = std::fs::read(path).map_err(|cause| io("read-finalized-dhat", path, cause))?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|cause| {
        Failure::Json(JsonCause {
            operation: "decode-finalized-dhat",
            path: path.to_owned(),
            cause,
            input: bytes,
        })
    })?;
    let reason = if !value.is_object() {
        Some(ArtifactReason::NotObject)
    } else if value.get("dhatFileVersion").is_none() {
        Some(ArtifactReason::MissingVersion)
    } else if value.get("pps").is_none() {
        Some(ArtifactReason::MissingPoints)
    } else {
        None
    };
    if let Some(refusal_reason) = reason {
        return Err(Failure::Artifact {
            path: path.to_owned(),
            reason: refusal_reason,
            actual: Some(value),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn native_io_keeps_original_source_and_structured_errno() {
        use super::Failure;
        let cause = super::io(
            "open",
            std::path::Path::new("/missing"),
            std::io::Error::from_raw_os_error(2),
        );
        if let Failure::Io(original) = &cause {
            assert!(
                std::error::Error::source(original).is_some(),
                "native source retained"
            );
        }
        let wire = serde_json::to_value(cause).expect("whole native error wire");
        assert_eq!(wire["Io"]["raw_os_error"], 2_i32, "native errno survives");
        assert_eq!(wire["Io"]["operation"], "open", "operation survives");
        assert_eq!(wire["Io"]["path"], "/missing", "actual path survives");
    }
}
