// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Request-bound provider results.

use serde::Serialize;

use super::super::{
    PredecisionProposalPool, PredecisionUnsupportedReason, provider_digest::request_digest,
};
use super::{
    PredecisionFactoredDomain, PredecisionNeighborhoodDomainRequest, PredecisionOperatorDomain,
    PredecisionOperatorDomainRequest, PredecisionProposalPoolProjection,
    PredecisionProposalPoolRequest, PredecisionRepairDomainRequest, PredecisionRunStartAuthority,
    PredecisionRunStartRequest,
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionProviderResult<T> {
    response: ProviderResponse<T>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
enum ProviderResponse<T> {
    Validated {
        value: T,
        request_digest: [u8; 32],
    },
    Unsupported {
        reason: PredecisionUnsupportedReason,
    },
}

impl<T> PredecisionProviderResult<T> {
    pub const fn unsupported() -> Self {
        Self {
            response: ProviderResponse::Unsupported {
                reason: PredecisionUnsupportedReason::CapabilityUnavailable,
            },
        }
    }

    pub fn from_validated<R: Serialize>(request: &R, value: T) -> Self {
        match Self::try_from_validated(request, value) {
            Ok(result) => result,
            Err(_error) => Self {
                response: ProviderResponse::Unsupported {
                    reason: PredecisionUnsupportedReason::BackendEvidenceUnavailable,
                },
            },
        }
    }

    pub fn try_from_validated<R: Serialize>(
        request: &R,
        value: T,
    ) -> Result<Self, PredecisionProviderRequestError> {
        Ok(Self {
            response: ProviderResponse::Validated {
                value,
                request_digest: request_digest(request)?,
            },
        })
    }

    pub(super) fn revalidate<R: Serialize>(
        self,
        request: &R,
    ) -> Result<T, PredecisionProviderRequestError> {
        let expected_digest = request_digest(request)?;
        match self.response {
            ProviderResponse::Validated {
                value,
                request_digest: expected,
            } if expected == expected_digest => Ok(value),
            ProviderResponse::Validated { .. } => {
                Err(PredecisionProviderRequestError::RequestMismatch)
            }
            ProviderResponse::Unsupported { reason } => {
                Err(PredecisionProviderRequestError::Unsupported { reason })
            }
        }
    }
}

impl PredecisionProviderResult<PredecisionOperatorDomain> {
    pub fn revalidate_operator(
        self,
        request: &PredecisionOperatorDomainRequest,
    ) -> Result<PredecisionOperatorDomain, PredecisionProviderRequestError> {
        let value = self.revalidate(request)?;
        value
            .validate_for_request(request.state(), request.coordinate())
            .map_err(|_error| PredecisionProviderRequestError::MalformedResponse)?;
        if value.entries().len() != request.configured_actions().len()
            || value
                .entries()
                .iter()
                .zip(request.configured_actions())
                .any(|(entry, action)| entry.action != *action)
        {
            return Err(PredecisionProviderRequestError::MalformedResponse);
        }
        Ok(value)
    }
}

impl PredecisionProviderResult<PredecisionFactoredDomain> {
    pub fn revalidate_neighborhood(
        self,
        request: &PredecisionNeighborhoodDomainRequest,
    ) -> Result<PredecisionFactoredDomain, PredecisionProviderRequestError> {
        let value = self.revalidate(request)?;
        value
            .validate_for_request(
                request.state(),
                request.selected_action(),
                request.coordinate(),
            )
            .map_err(|_error| PredecisionProviderRequestError::MalformedResponse)?;
        Ok(value)
    }

    pub fn revalidate_repair(
        self,
        request: &PredecisionRepairDomainRequest,
    ) -> Result<PredecisionFactoredDomain, PredecisionProviderRequestError> {
        let value = self.revalidate(request)?;
        value
            .validate_for_request(
                request.state(),
                request.selected_action(),
                request.coordinate(),
            )
            .map_err(|_error| PredecisionProviderRequestError::MalformedResponse)?;
        Ok(value)
    }
}

impl PredecisionProviderResult<PredecisionRunStartAuthority> {
    pub(super) fn revalidate_run_start(
        self,
        request: &PredecisionRunStartRequest,
    ) -> Result<PredecisionRunStartAuthority, PredecisionProviderRequestError> {
        let value = self.revalidate(request)?;
        value
            .validate()
            .map_err(|_error| PredecisionProviderRequestError::MalformedResponse)?;
        if value.state != *request.state() {
            return Err(PredecisionProviderRequestError::MalformedResponse);
        }
        Ok(value)
    }
}

impl PredecisionProviderResult<PredecisionProposalPool> {
    pub fn revalidate_proposal_projection(
        self,
        request: &PredecisionProposalPoolRequest,
        projection: &PredecisionProposalPoolProjection,
    ) -> Result<PredecisionProposalPool, PredecisionProviderRequestError> {
        let value = self.revalidate(request)?;
        value
            .validate()
            .map_err(|_error| PredecisionProviderRequestError::MalformedResponse)?;
        if value.state != *projection.state()
            || value.candidates != projection.candidates()
            || value.accounting.declared_bound != projection.declared_bound()
        {
            return Err(PredecisionProviderRequestError::MalformedResponse);
        }
        Ok(value)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error, serde::Serialize)]
pub enum PredecisionProviderRequestError {
    #[error("predecision provider result is bound to another request")]
    RequestMismatch,
    #[error("predecision provider capability is unsupported: {reason:?}")]
    Unsupported {
        reason: PredecisionUnsupportedReason,
    },
    #[error("predecision provider request is invalid")]
    InvalidRequest,
    #[error("predecision provider returned a malformed validated payload")]
    MalformedResponse,
    #[error("failed to encode typed predecision request: {message}")]
    Serialization { message: String },
}
