// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use serde::Serialize;

use super::super::{
    LnsConfigApplicability as Applicability, LnsConfigDiscoveryError, LnsConfigPath,
    LnsConfigPathSegment as Segment, LnsConfigRuntimeResolution as RuntimeResolution,
    LnsConfigStructuredTypeId, LnsConfigValue as Value, ResolvedLnsConfigOccurrence as Occurrence,
};
use crate::{OperatorSelectionDebugMode, OperatorSelectionPolicy};

pub(super) fn scalar(
    path: &[&str],
    actual: u64,
    default: Option<u64>,
    applicability: Applicability,
) -> Occurrence {
    configured(
        field_path(path),
        Value::UnsignedScalar(actual),
        default.map(Value::UnsignedScalar),
        applicability,
    )
}

pub(super) fn configured(
    path: LnsConfigPath,
    value: Value,
    default: Option<Value>,
    applicability: Applicability,
) -> Occurrence {
    let differs = default
        .as_ref()
        .is_some_and(|default_value| default_value != &value);
    Occurrence::new(
        path,
        value.clone(),
        differs,
        applicability,
        RuntimeResolution::ConfigResolved { value },
    )
}

pub(super) fn structured(
    type_id: &str,
    value: &impl Serialize,
) -> Result<Value, LnsConfigDiscoveryError> {
    serde_json::to_value(value)
        .map(|serialized_value| Value::TypedStructured {
            type_id: LnsConfigStructuredTypeId::new(type_id),
            value: serialized_value,
        })
        .map_err(|error| LnsConfigDiscoveryError::CanonicalSerialization {
            message: error.to_string(),
        })
}

pub(super) fn field_path(names: &[&str]) -> LnsConfigPath {
    super::super::common::field_path(names)
}

pub(super) fn variant_path(owner: &[&str], variant: &str, payload: &[&str]) -> LnsConfigPath {
    super::super::common::variant_path(owner, variant, payload)
}

pub(super) fn collection_path(
    owner: &[&str],
    index: usize,
    stable_id: &str,
    payload: &[&str],
) -> LnsConfigPath {
    let mut segments = field_path(owner).segments().to_vec();
    segments.push(Segment::collection_entry(index_to_u64(index), stable_id));
    segments.extend(payload.iter().map(|name| Segment::field(*name)));
    LnsConfigPath::new(segments)
}

pub(super) fn score_level_path(owner: &[&str], index: usize, level: &str) -> LnsConfigPath {
    let mut segments = field_path(owner).segments().to_vec();
    segments.push(Segment::score_level(index_to_u64(index), level));
    LnsConfigPath::new(segments)
}

#[expect(
    clippy::expect_used,
    reason = "Rust supports usize only on targets whose indices fit in the canonical u64 path representation"
)]
pub(super) fn index_to_u64(index: usize) -> u64 {
    u64::try_from(index).expect("configuration index must fit in the canonical u64 representation")
}

pub(super) const fn applicability(enabled: bool) -> Applicability {
    if enabled {
        Applicability::Applicable
    } else {
        Applicability::Disabled
    }
}

pub(super) fn configured_selection_name(value: &OperatorSelectionPolicy) -> String {
    value.configured_kind().label().into()
}

pub(super) fn effective_selection_name(
    value: &OperatorSelectionPolicy,
    debug_mode: OperatorSelectionDebugMode,
) -> String {
    value.kind(debug_mode).label().into()
}

pub(super) fn debug_name(value: OperatorSelectionDebugMode) -> String {
    match value {
        OperatorSelectionDebugMode::None => "none",
        OperatorSelectionDebugMode::ForceRoundRobin => "force-round-robin",
        OperatorSelectionDebugMode::ForceStaticWeighted => "force-static-weighted",
    }
    .into()
}
