// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Deterministic caller-defined seed improvement before ordinary LNS.

mod candidate_ledger;
mod emission;
#[path = "pre_lns/execution.rs"]
mod execution;
#[path = "pre_lns/model.rs"]
mod model;
#[path = "pre_lns/registry.rs"]
mod registry;
#[path = "pre_lns/resource.rs"]
mod resource;
mod transaction;

pub(in crate::lns) use execution::{PreLnsRuntime, execute_pre_lns};
pub use model::{
    OperatorLifecycleKind, PRE_LNS_SELECTION_SCHEMA_VERSION,
    PRE_LNS_SELECTION_TRANSITION_SCHEMA_VERSION, PreLnsAssignmentScope, PreLnsCandidateLedger,
    PreLnsCandidateLedgerEntry, PreLnsCandidateLedgerOutcome, PreLnsCandidateOrigin,
    PreLnsExecutionError, PreLnsHeuristic, PreLnsHeuristicError, PreLnsNoSelectionReason,
    PreLnsObjectivePrimaryError, PreLnsObjectiveTransactionError, PreLnsScopeError,
    PreLnsScopeOutcome, PreLnsSelectionRecord, PreLnsSelectionTransition,
};
pub use registry::{
    OperatorLifecycleBindings, OperatorLifecycleRegistries, PreLnsBinding, PreLnsPreflightError,
    PreLnsRegistry,
};
pub use resource::{
    MeasurementAvailability, PRE_LNS_MAX_CANONICAL_SELECTION_RECORD_BYTES,
    PRE_LNS_RESOURCE_LIMITS_SCHEMA_VERSION, PreLnsBrowserContainment, PreLnsObservedResources,
    PreLnsResourceLimitsV1, PreLnsRssMeasurementSource, PreLnsValidationArtifact,
    PreLnsValidationEligibilityError, PreLnsValidationManifestV1, PreLnsValidationObservationV1,
    PreLnsValidationPlatform,
};
