// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Streaming finite occurrence accounting and canonical digest construction.

use std::collections::BTreeSet;

use blake3::Hasher;

use super::{FiniteEnumerationFailure, FiniteEnumerationOutcome, FiniteOccurrenceDecision};
use crate::CertificateDigest;
use crate::domain_enumeration::DomainScope;
use crate::domain_enumeration::certificate::ProjectionDigestBuilder;

pub(in crate::domain_enumeration) struct FiniteAccumulator {
    declared_cardinality: u64,
    visited_count: u64,
    rejected_count: u64,
    retained_count: u64,
    aliased_count: u64,
    seen: BTreeSet<Vec<u8>>,
    hasher: Hasher,
    projection: ProjectionDigestBuilder,
}

impl FiniteAccumulator {
    pub(in crate::domain_enumeration) fn new(declared_cardinality: u64) -> Self {
        let mut hasher = Hasher::new();
        hasher.update(b"constraint-solver/finite-occurrences/v2");
        Self {
            declared_cardinality,
            visited_count: 0,
            rejected_count: 0,
            retained_count: 0,
            aliased_count: 0,
            seen: BTreeSet::new(),
            hasher,
            projection: ProjectionDigestBuilder::new(),
        }
    }

    pub(in crate::domain_enumeration) fn push(
        &mut self,
        decision: &FiniteOccurrenceDecision,
    ) -> Result<(), FiniteEnumerationFailure> {
        let ordinal = self.visited_count;
        self.visited_count = self
            .visited_count
            .checked_add(1)
            .ok_or(FiniteEnumerationFailure::ArithmeticOverflow)?;
        if self.visited_count > self.declared_cardinality {
            return Err(FiniteEnumerationFailure::CardinalityMismatch);
        }
        self.hasher.update(&ordinal.to_be_bytes());
        match decision {
            FiniteOccurrenceDecision::Candidate { fingerprint } => {
                self.hasher.update(&[0]);
                update_len_prefixed(&mut self.hasher, fingerprint)?;
                if self.seen.insert(fingerprint.clone()) {
                    self.retained_count = increment(self.retained_count)?;
                    self.projection
                        .push(fingerprint)
                        .map_err(|_error| FiniteEnumerationFailure::ArithmeticOverflow)?;
                } else {
                    self.aliased_count = increment(self.aliased_count)?;
                }
            }
            FiniteOccurrenceDecision::Rejected { code, evidence } => {
                self.hasher.update(&[1]);
                update_len_prefixed(&mut self.hasher, code.as_bytes())?;
                update_len_prefixed(&mut self.hasher, evidence)?;
                self.rejected_count = increment(self.rejected_count)?;
            }
        }
        Ok(())
    }

    pub(in crate::domain_enumeration) fn finish(
        self,
        scope: DomainScope,
    ) -> Result<FiniteEnumerationOutcome, FiniteEnumerationFailure> {
        if self.visited_count != self.declared_cardinality {
            return Err(FiniteEnumerationFailure::CardinalityMismatch);
        }
        Ok(FiniteEnumerationOutcome {
            scope,
            declared_cardinality: self.declared_cardinality,
            visited_count: self.visited_count,
            rejected_count: self.rejected_count,
            retained_count: self.retained_count,
            aliased_count: self.aliased_count,
            occurrence_digest: CertificateDigest::new(*self.hasher.finalize().as_bytes()),
            retained_projection_digest: self.projection.finish(),
        })
    }

    pub(in crate::domain_enumeration) fn digest(&self) -> CertificateDigest {
        CertificateDigest::new(*self.hasher.clone().finalize().as_bytes())
    }
}

fn increment(value: u64) -> Result<u64, FiniteEnumerationFailure> {
    value
        .checked_add(1)
        .ok_or(FiniteEnumerationFailure::ArithmeticOverflow)
}

fn update_len_prefixed(hasher: &mut Hasher, value: &[u8]) -> Result<(), FiniteEnumerationFailure> {
    let length = u64::try_from(value.len())
        .map_err(|_error| FiniteEnumerationFailure::ArithmeticOverflow)?;
    hasher.update(&length.to_be_bytes());
    hasher.update(value);
    Ok(())
}
