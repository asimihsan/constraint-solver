// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Backend-neutral proposal-pool projection and request binding.

use serde::Serialize;

use super::{PredecisionProviderRequestError, PredecisionStateRef};
use crate::lns::predecision::provider_digest::request_digest;
use crate::lns::predecision::{PredecisionProposalCandidate, PredecisionProposalPool};

/// Typed bounded proposal-pool request bound to raw ranking facts.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionProposalPoolRequest {
    state: PredecisionStateRef,
    projection_digest: [u8; 32],
}

impl PredecisionProposalPoolRequest {
    pub fn new(
        state: PredecisionStateRef,
        projection: &PredecisionProposalPoolProjection,
    ) -> Result<Self, PredecisionProviderRequestError> {
        state
            .validate()
            .map_err(|_error| PredecisionProviderRequestError::InvalidRequest)?;
        projection
            .validate()
            .map_err(|_error| PredecisionProviderRequestError::InvalidRequest)?;
        if projection.state != state {
            return Err(PredecisionProviderRequestError::InvalidRequest);
        }
        Ok(Self {
            state,
            projection_digest: request_digest(projection)?,
        })
    }

    pub const fn state(&self) -> &PredecisionStateRef {
        &self.state
    }

    pub const fn projection_digest(&self) -> &[u8; 32] {
        &self.projection_digest
    }

    pub(super) fn validate(&self) -> Result<(), PredecisionProviderRequestError> {
        self.state
            .validate()
            .map_err(|_error| PredecisionProviderRequestError::InvalidRequest)
    }
}

/// Backend-neutral final ranking facts supplied before a proposal pool is sealed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionProposalPoolProjection {
    state: PredecisionStateRef,
    candidates: Vec<PredecisionProposalCandidate>,
    declared_bound: u64,
}

impl PredecisionProposalPoolProjection {
    pub fn new(
        state: PredecisionStateRef,
        candidates: Vec<PredecisionProposalCandidate>,
        declared_bound: u64,
    ) -> Result<Self, PredecisionProviderRequestError> {
        let projection = Self {
            state,
            candidates,
            declared_bound,
        };
        projection.validate()?;
        Ok(projection)
    }

    pub fn validate(&self) -> Result<(), PredecisionProviderRequestError> {
        self.state
            .validate()
            .map_err(|_error| PredecisionProviderRequestError::InvalidRequest)?;
        let count = u64::try_from(self.candidates.len())
            .map_err(|_error| PredecisionProviderRequestError::InvalidRequest)?;
        if count > self.declared_bound {
            return Err(PredecisionProviderRequestError::InvalidRequest);
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut fingerprints = std::collections::BTreeSet::new();
        for (ordinal, candidate) in self.candidates.iter().enumerate() {
            if candidate.canonical_ordinal
                != u64::try_from(ordinal)
                    .map_err(|_error| PredecisionProviderRequestError::InvalidRequest)?
                || candidate.candidate_id.as_str().trim().is_empty()
                || candidate.assignment_fingerprint.as_str().trim().is_empty()
                || !ids.insert(candidate.candidate_id.clone())
                || !fingerprints.insert(candidate.assignment_fingerprint.clone())
            {
                return Err(PredecisionProviderRequestError::InvalidRequest);
            }
        }
        Ok(())
    }

    pub const fn state(&self) -> &PredecisionStateRef {
        &self.state
    }

    pub fn candidates(&self) -> &[PredecisionProposalCandidate] {
        &self.candidates
    }

    pub const fn declared_bound(&self) -> u64 {
        self.declared_bound
    }

    /// Copies complete raw ranking facts from a sealed pool for compatibility fixtures.
    #[must_use]
    pub fn from_pool(pool: &PredecisionProposalPool) -> Self {
        Self {
            state: pool.state.clone(),
            candidates: pool.candidates.clone(),
            declared_bound: pool.accounting.declared_bound,
        }
    }
}
