// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Request-validating provider callback facades.

use super::super::PredecisionProposalPool;
use super::{
    PredecisionFactoredDomain, PredecisionNeighborhoodDomainRequest, PredecisionOperatorDomain,
    PredecisionOperatorDomainRequest, PredecisionProposalPoolProjection,
    PredecisionProposalPoolRequest, PredecisionProviderRequestError, PredecisionProviderResult,
    PredecisionRepairDomainRequest, PredecisionRunStartAuthority, PredecisionRunStartRequest,
    PredecisionStateRef, PredecisionStateRequest, neighborhood_digest, subproblem_digest,
};
use crate::{Neighborhood, RepairSubproblem};

pub trait PredecisionStateProvider<P: ?Sized> {
    fn state_ref(
        &self,
        _problem: &P,
        _request: &PredecisionStateRequest,
    ) -> PredecisionProviderResult<PredecisionStateRef> {
        PredecisionProviderResult::unsupported()
    }

    fn query_state_ref(
        &self,
        problem: &P,
        request: &PredecisionStateRequest,
    ) -> Result<PredecisionStateRef, PredecisionProviderRequestError> {
        request.validate()?;
        let value = self.state_ref(problem, request).revalidate(request)?;
        if value.visit() != request.visit()
            || value.coordinate() != request.coordinate()
            || value.policy_id() != request.policy_id()
            || value.prechoice_domain_id() != request.prechoice_domain_id()
        {
            return Err(PredecisionProviderRequestError::MalformedResponse);
        }
        Ok(value)
    }

    fn run_start_authority(
        &self,
        _problem: &P,
        _request: &PredecisionRunStartRequest,
    ) -> PredecisionProviderResult<PredecisionRunStartAuthority> {
        PredecisionProviderResult::unsupported()
    }

    fn query_run_start(
        &self,
        problem: &P,
        request: &PredecisionRunStartRequest,
    ) -> Result<PredecisionRunStartAuthority, PredecisionProviderRequestError> {
        request.validate()?;
        self.run_start_authority(problem, request)
            .revalidate_run_start(request)
    }
}

pub trait PredecisionOperatorDomainProvider<P: ?Sized> {
    fn operator_domain(
        &self,
        _problem: &P,
        _request: &PredecisionOperatorDomainRequest,
    ) -> PredecisionProviderResult<PredecisionOperatorDomain> {
        PredecisionProviderResult::unsupported()
    }

    fn query_operator_domain(
        &self,
        problem: &P,
        request: &PredecisionOperatorDomainRequest,
    ) -> Result<PredecisionOperatorDomain, PredecisionProviderRequestError> {
        request.validate()?;
        self.operator_domain(problem, request)
            .revalidate_operator(request)
    }
}

pub trait PredecisionNeighborhoodDomainProvider<P: ?Sized> {
    fn neighborhood_domain(
        &self,
        _problem: &P,
        _request: &PredecisionNeighborhoodDomainRequest,
    ) -> PredecisionProviderResult<PredecisionFactoredDomain> {
        PredecisionProviderResult::unsupported()
    }

    fn query_neighborhood_domain(
        &self,
        problem: &P,
        request: &PredecisionNeighborhoodDomainRequest,
    ) -> Result<PredecisionFactoredDomain, PredecisionProviderRequestError> {
        request.validate()?;
        self.neighborhood_domain(problem, request)
            .revalidate_neighborhood(request)
    }
}

pub trait PredecisionRepairDomainProvider<P: ?Sized> {
    fn repair_domain(
        &self,
        _problem: &P,
        _request: &PredecisionRepairDomainRequest,
        _neighborhood: &Neighborhood,
        _subproblem: &RepairSubproblem,
    ) -> PredecisionProviderResult<PredecisionFactoredDomain> {
        PredecisionProviderResult::unsupported()
    }

    fn query_repair_domain(
        &self,
        problem: &P,
        request: &PredecisionRepairDomainRequest,
        neighborhood: &Neighborhood,
        subproblem: &RepairSubproblem,
    ) -> Result<PredecisionFactoredDomain, PredecisionProviderRequestError> {
        request.validate()?;
        if neighborhood_digest(neighborhood)? != *request.neighborhood_digest()
            || subproblem_digest(subproblem)? != *request.subproblem_digest()
        {
            return Err(PredecisionProviderRequestError::InvalidRequest);
        }
        self.repair_domain(problem, request, neighborhood, subproblem)
            .revalidate_repair(request)
    }
}

/// Pure provider for sealing backend-neutral final ranking facts.
pub trait PredecisionProposalPoolProvider<P: ?Sized> {
    fn proposal_pool(
        &self,
        _problem: &P,
        _request: &PredecisionProposalPoolRequest,
        _projection: &PredecisionProposalPoolProjection,
    ) -> PredecisionProviderResult<PredecisionProposalPool> {
        PredecisionProviderResult::unsupported()
    }

    fn query_proposal_pool(
        &self,
        problem: &P,
        request: &PredecisionProposalPoolRequest,
        projection: &PredecisionProposalPoolProjection,
    ) -> Result<PredecisionProposalPool, PredecisionProviderRequestError> {
        request.validate()?;
        projection
            .validate()
            .map_err(|_error| PredecisionProviderRequestError::InvalidRequest)?;
        if projection.state() != request.state() {
            return Err(PredecisionProviderRequestError::InvalidRequest);
        }
        self.proposal_pool(problem, request, projection)
            .revalidate_proposal_projection(request, projection)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct UnsupportedPredecisionProvider;
impl<P: ?Sized> PredecisionOperatorDomainProvider<P> for UnsupportedPredecisionProvider {}
impl<P: ?Sized> PredecisionNeighborhoodDomainProvider<P> for UnsupportedPredecisionProvider {}
impl<P: ?Sized> PredecisionRepairDomainProvider<P> for UnsupportedPredecisionProvider {}
impl<P: ?Sized> PredecisionProposalPoolProvider<P> for UnsupportedPredecisionProvider {}
impl<P: ?Sized> PredecisionStateProvider<P> for UnsupportedPredecisionProvider {}
