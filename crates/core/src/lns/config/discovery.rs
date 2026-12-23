// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Typed, deterministic discovery model for canonical LNS configuration.

#[path = "discovery/common.rs"]
mod common;
#[path = "discovery/constraint.rs"]
mod constraint;
#[path = "discovery/dirichlet_ts.rs"]
mod dirichlet_ts;
#[path = "discovery/envelope.rs"]
mod envelope;
#[path = "discovery/path.rs"]
mod path;
#[path = "discovery/resolved.rs"]
mod resolved;
#[path = "discovery/schedule.rs"]
mod schedule;
#[path = "discovery/schema.rs"]
mod schema;
#[path = "discovery/segmented.rs"]
mod segmented;
#[path = "discovery/semantics.rs"]
mod semantics;
#[path = "discovery/ucb.rs"]
mod ucb;
#[path = "discovery/value.rs"]
mod value;

pub(super) use resolved::resolved;
pub(super) use schema::schema;

pub use constraint::{
    LnsConfigConstraintDescriptor, LnsConfigConstraintId, LnsConfigConstraintKind,
    LnsConfigConstraintOperand, LnsConfigConstraintOperandRole, LnsConfigConstraintOperandScope,
};
pub use envelope::{
    LnsConfigDiscoveryError, LnsConfigFieldSchema, LnsConfigSchema, ResolvedLnsConfigDiscovery,
    ResolvedLnsConfigOccurrence,
};
pub use path::{LnsConfigPath, LnsConfigPathSegment};
pub use semantics::{
    LnsConfigActivationCondition, LnsConfigApplicability, LnsConfigComparator,
    LnsConfigComparisonReference, LnsConfigCountedEvent, LnsConfigFieldSemantics,
    LnsConfigRuntimeContext, LnsConfigRuntimeResolution, LnsConfigZeroSemantics,
};
pub use value::{
    LnsConfigSchemaKind, LnsConfigScoreLevelValue, LnsConfigStructuredTypeId, LnsConfigValue,
};

/// Schema version for static and resolved LNS configuration discovery.
pub const LNS_CONFIG_DISCOVERY_SCHEMA_VERSION: u32 = 1;
