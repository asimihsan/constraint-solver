// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License,
// v. 2.0. If a copy of the MPL was not distributed with this file, You can
// obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generic contracts for offline operator-domain enumeration.
//!
//! This module is deliberately independent from the online selector. It owns
//! classification, canonical boundary values, and completion evidence;
//! domain adapters own state, action construction, and semantic checking.

mod certificate;
mod enumerator;
mod manifest;
mod oracle;
mod ports;
mod resume;
mod symbolic_proof;
mod tree;

pub(crate) fn canonical_projection_digest(entries: &[Vec<u8>]) -> CanonicalProjectionDigest {
    certificate::canonical_projection_digest(entries)
}

pub use certificate::{
    AggregateCompletionCertificate, AggregateConstituentCertificate, AggregateConstituentKind,
    CanonicalProjectionDigest, CertificateDigest, CertificateValidationError,
    CompleteFiniteCertificate, CompletionCertificate, CompletionDisposition,
    HybridCoverageCertificate, OracleFailure, OracleFailureKind, PausedCheckpoint,
    ProjectedDomainClaim, SampledCoverageCertificate, SymbolicAllLegalAssignmentsCertificate,
    SymbolicInfeasibilityCertificate, SymbolicValueCertificate,
};
pub use enumerator::{
    DomainScope, FiniteEnumerationFailure, FiniteEnumerationOutcome, FiniteOccurrenceDecision,
    SampledEnumerationOutcome, SamplingStratum, ShardError, ShardMerger, ShardOutput, ShardRange,
    SymbolicBackendResult, SymbolicRequestRole, SymbolicValidationError, enumerate_finite,
    enumerate_stratified, validate_symbolic_result,
};
pub use manifest::{
    AggregateCoverage, AggregateDomainComposition, CanonicalIdentityDigest, DomainClassification,
    DomainDimensionManifest, EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION, ExhaustivenessManifest,
    ExhaustivenessManifestValidationError, FiniteEnumeratedDimension, FiniteSymbolicDimension,
    ManifestClassification, OperatorExhaustivenessManifest, OperatorRegistry, StratificationPolicy,
    Stratum, SymbolicObjectivePolicy, SymbolicTiePolicy, SymbolicVariableDomain,
};
pub use oracle::{
    CompletionCertificationError, CompletionOracle, OracleContextDigest, OracleContextError,
    OracleValidationContext, ValidatedAggregateCompletion, ValidatedCompletionCertificate,
};
pub use ports::{
    BoundaryFace, CanonicalPortPosition, ExactRational, FacePortCounts, FacePortError,
    canonical_port_position, canonical_port_positions, canonical_port_positions_all_faces,
    canonical_port_positions_by_face,
};
pub use resume::{
    CheckpointAuthority, EnumerationRunIdentity, FiniteEnumerationCheckpoint, FiniteRunDisposition,
    ResumeError, resume_finite, run_finite_until,
};
pub use symbolic_proof::{
    CheckedSymbolicCompletion, ExhaustiveSymbolicProofChecker, RawSymbolicAssignment,
    RawSymbolicProofEvidence, RawSymbolicProofStatus, RawSymbolicProofStreamEvidence,
    StreamingProofStats, StreamingSymbolicDomainProofBackend, SymbolicAssignmentRejection,
    SymbolicBlockingPolicy, SymbolicCpRequest, SymbolicDomainProofBackend,
    SymbolicOrderedProjection, SymbolicProjectedValue, SymbolicProjectionAccounting,
    SymbolicProjectionDecision, SymbolicProjectionEvaluator, SymbolicProofBackendError,
    SymbolicProofCheckError, SymbolicProofCheckpoint, SymbolicProofRunDisposition,
    SymbolicProofStreamDigest, SymbolicProofStreamRunDisposition, SymbolicReplayPolicy,
    SymbolicRequestValidationError, SymbolicValueBinding, ValidatedSymbolicCpRequest,
};
pub use tree::{
    CanonicalTreeShardPlan, CertifiedActionDomain, CheckpointValidationError,
    DeterministicTreeExpansionReport, DeterministicTreeNodeProjection, DeterministicTreeRunReport,
    EnumerationCheckpoint, FiniteTreeDepth, TreeDomainRun, TreeExpansionAdapter,
    TreeExpansionError, TreeExpansionReport, TreeIdentityError, TreeNodeCertificate,
    TreeNodeIdentity, TreeNodeIdentityDigest, TreePath, TreePrefixShard, TreeProofCursor,
    TreeReplayCheckpoint, TreeRunDisposition, TreeRunIdentity, TreeShardError, TreeShardMerger,
    TreeShardOutput, execute_tree_shard, expand_tree, plan_tree_shards, resume_tree_until,
    run_tree_until,
};
