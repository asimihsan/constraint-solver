// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical retained-projection claims and semantic aggregate digest.

#![expect(
    clippy::big_endian_bytes,
    clippy::as_conversions,
    reason = "canonical projection encoder uses fixed-width binary fields"
)]

use serde::{Deserialize, Serialize};

use super::{AggregateConstituentCertificate, AggregateConstituentKind};
use crate::domain_enumeration::DomainScope;

/// Digest of the exact canonical retained projection sequence.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct CanonicalProjectionDigest([u8; 32]);

impl CanonicalProjectionDigest {
    pub(crate) const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Returns digest bytes without reinterpretation.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub(super) fn is_zero(&self) -> bool {
        self.0.iter().all(|byte| *byte == 0)
    }
}

/// Read-only claim for one exact projected domain.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProjectedDomainClaim {
    scope: DomainScope,
    count: u64,
    digest: CanonicalProjectionDigest,
}

impl ProjectedDomainClaim {
    pub(crate) const fn from_parts(
        scope: DomainScope,
        count: u64,
        digest: CanonicalProjectionDigest,
    ) -> Self {
        Self {
            scope,
            count,
            digest,
        }
    }

    /// Returns the exact manifest constituent scope.
    #[must_use]
    pub const fn scope(&self) -> &DomainScope {
        &self.scope
    }

    /// Returns the number of retained projected actions.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// Returns the canonical digest of retained projected actions.
    #[must_use]
    pub const fn digest(&self) -> &CanonicalProjectionDigest {
        &self.digest
    }
}

/// Shared canonical encoder for retained projection entries.
pub(in crate::domain_enumeration) struct ProjectionDigestBuilder {
    hasher: blake3::Hasher,
    count: u64,
}

/// Computes the shared canonical digest for exact ordered retained rows.
/// Callers cannot construct a digest directly; this helper is crate-visible so
/// oracle-owned predecision validation uses the identical typed preimage.
pub(in crate::domain_enumeration) fn canonical_projection_digest(
    entries: &[Vec<u8>],
) -> CanonicalProjectionDigest {
    let mut builder = ProjectionDigestBuilder::new();
    for entry in entries {
        if builder.push(entry).is_err() {
            return CanonicalProjectionDigest::from_bytes([0; 32]);
        }
    }
    builder.finish()
}

impl ProjectionDigestBuilder {
    pub(in crate::domain_enumeration) fn new() -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"constraint-solver/canonical-projection/v1");
        Self { hasher, count: 0 }
    }

    pub(in crate::domain_enumeration) fn push(&mut self, entry: &[u8]) -> Result<(), ()> {
        let ordinal = self.count;
        let length = u64::try_from(entry.len()).map_err(|_error| ())?;
        self.hasher.update(&ordinal.to_be_bytes());
        self.hasher.update(&length.to_be_bytes());
        self.hasher.update(entry);
        self.count = self.count.checked_add(1).ok_or(())?;
        Ok(())
    }

    pub(in crate::domain_enumeration) fn finish(self) -> CanonicalProjectionDigest {
        let mut hasher = self.hasher;
        hasher.update(&self.count.to_be_bytes());
        CanonicalProjectionDigest::from_bytes(*hasher.finalize().as_bytes())
    }
}

pub(in crate::domain_enumeration) fn combined_projection_digest(
    claims: &[AggregateConstituentCertificate],
) -> CanonicalProjectionDigest {
    let mut builder = ProjectionDigestBuilder::new();
    for claim in claims {
        let mut entry = Vec::new();
        append_len_prefixed(&mut entry, claim.scope.operator_id().as_bytes());
        append_len_prefixed(&mut entry, claim.scope.dimension_id().as_bytes());
        entry.push(match claim.kind {
            AggregateConstituentKind::Finite => 0,
            AggregateConstituentKind::Symbolic => 1,
            AggregateConstituentKind::Sampled => 2,
        });
        entry.extend_from_slice(&claim.action_count.to_be_bytes());
        entry.extend_from_slice(claim.projection_digest.as_bytes());
        if builder.push(&entry).is_err() {
            return CanonicalProjectionDigest::from_bytes([0; 32]);
        }
    }
    builder.finish()
}

fn append_len_prefixed(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&(value.len() as u64).to_be_bytes());
    output.extend_from_slice(value);
}
