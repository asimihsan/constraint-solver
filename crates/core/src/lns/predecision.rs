// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Leakage-safe domain contracts observed before LNS choices.

mod certification;
#[expect(
    clippy::redundant_pub_crate,
    reason = "oracle accesses this crate-private proof draft module"
)]
pub(crate) mod coverage;
mod domain;
mod domain_factored_validation;
mod errors;
mod online;
mod operator;
mod proposal;
mod provider;
mod provider_digest;
mod run_start;
mod state;
mod validation;

pub use coverage::{
    CertifiedPredecisionCoverage, PredecisionAuthorityValidationError, PredecisionCoverageClass,
    PredecisionDomainDisposition, ProofScope,
};
pub use domain::{
    PREDECISION_DOMAIN_SCHEMA_VERSION, PredecisionDomainDigest, PredecisionFactoredDomain,
    PredecisionFactoredParameter, PredecisionFactoredVariable, PredecisionFactoredVariableRef,
    PredecisionHardConstraint, PredecisionOperatorDomain, PredecisionUnsupportedReason,
};
pub use errors::{PredecisionCertificationError, PredecisionDomainValidationError};
pub(in crate::lns) use online::PredecisionOnlineRuntime;
pub use online::PredecisionProviderBundle;
pub use operator::{
    PredecisionOperatorEligibility, PredecisionOperatorEntry,
    PredecisionOperatorIneligibilityReason,
};
pub use proposal::{
    PredecisionProposalAccounting, PredecisionProposalCandidate, PredecisionProposalEligibility,
    PredecisionProposalPool, PredecisionProposalRejectionReason,
};
pub use provider::{
    PredecisionNeighborhoodDomainProvider, PredecisionNeighborhoodDomainRequest,
    PredecisionOperatorDomainProvider, PredecisionOperatorDomainRequest,
    PredecisionProposalPoolProjection, PredecisionProposalPoolProvider,
    PredecisionProposalPoolRequest, PredecisionProviderRequestError, PredecisionProviderResult,
    PredecisionRepairDomainProvider, PredecisionRepairDomainRequest, PredecisionRunStartRequest,
    PredecisionStateProvider, PredecisionStateRequest, UnsupportedPredecisionProvider,
};
pub use run_start::{
    PredecisionConfigurationEligibility, PredecisionConfigurationEntry,
    PredecisionConfigurationSelection, PredecisionRunStartAuthority,
    PredecisionRunStartValidationError, PredecisionSearchConfigurationDomain,
};
pub use state::{
    PREDECISION_STATE_REF_SCHEMA_VERSION, PredecisionStateRef, PredecisionStateRefValidationError,
};
use validation::{count, digest, validate_envelope, validate_ordinals, validate_unique_nonempty};
