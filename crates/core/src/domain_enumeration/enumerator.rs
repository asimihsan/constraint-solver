// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Small deterministic algorithms for explicit, sampled, symbolic, and sharded work.

#![expect(
    clippy::big_endian_bytes,
    clippy::as_conversions,
    reason = "canonical occurrence digests use fixed-width big-endian lengths"
)]

use std::collections::BTreeMap;

use blake3::Hasher;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::certificate::{
    CertificateDigest, SymbolicAllLegalAssignmentsCertificate, SymbolicInfeasibilityCertificate,
    SymbolicValueCertificate,
};
use super::manifest::Stratum;
use super::resume::EnumerationRunIdentity;

mod accumulator;
mod scope;
mod symbolic;
pub(in crate::domain_enumeration) use accumulator::FiniteAccumulator;
pub use scope::DomainScope;
pub use symbolic::{SymbolicValidationError, validate_symbolic_result};

/// Result of visiting every declared explicit member once.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct FiniteEnumerationOutcome {
    scope: DomainScope,
    /// Declared cardinality.
    declared_cardinality: u64,
    /// Input occurrences visited.
    visited_count: u64,
    /// Input occurrences rejected by the typed callback.
    rejected_count: u64,
    /// First occurrence retained for each semantic fingerprint.
    retained_count: u64,
    /// Later convergent occurrences retained as aliases.
    aliased_count: u64,
    /// Digest of canonical callback occurrence order.
    occurrence_digest: CertificateDigest,
    /// Digest of first-retained semantic projections only.
    retained_projection_digest: super::certificate::CanonicalProjectionDigest,
}

impl FiniteEnumerationOutcome {
    /// Returns the exact manifest constituent key.
    #[must_use]
    pub const fn scope(&self) -> &DomainScope {
        &self.scope
    }
    /// Returns exact declared and realized accounting.
    #[must_use]
    pub const fn counts(&self) -> (u64, u64, u64, u64, u64) {
        (
            self.declared_cardinality,
            self.visited_count,
            self.rejected_count,
            self.retained_count,
            self.aliased_count,
        )
    }

    /// Returns the canonical occurrence digest.
    #[must_use]
    pub const fn occurrence_digest(&self) -> &CertificateDigest {
        &self.occurrence_digest
    }

    /// Returns the canonical retained projection digest.
    #[must_use]
    pub const fn retained_projection_digest(
        &self,
    ) -> &super::certificate::CanonicalProjectionDigest {
        &self.retained_projection_digest
    }
}

/// Typed result of visiting one declared explicit occurrence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum FiniteOccurrenceDecision {
    /// Candidate returned a validated semantic fingerprint.
    Candidate {
        /// Canonical semantic fingerprint bytes.
        fingerprint: Vec<u8>,
    },
    /// Candidate was rejected without disappearing from accounting.
    Rejected {
        /// Stable typed rejection code.
        code: String,
        /// Canonical evidence bytes owned by the domain adapter.
        evidence: Vec<u8>,
    },
}

/// Typed failures prevent a finite enumeration from being certified complete.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum FiniteEnumerationFailure {
    /// The source emitted too few or too many members.
    #[error("explicit source cardinality disagrees with declaration")]
    CardinalityMismatch,
    /// Domain callback rejected with a typed diagnostic.
    #[error("domain callback failed: {message}")]
    Callback {
        /// Callback diagnostic.
        message: String,
    },
    /// Visit accounting overflowed fixed-width counters.
    #[error("finite enumeration accounting overflowed")]
    ArithmeticOverflow,
    /// Sampling strata are empty, unnamed, or duplicated.
    #[error("sampling strata must be non-empty with unique non-empty identities")]
    InvalidStrata,
    /// Operator/dimension scope is empty.
    #[error("enumeration scope requires non-empty operator and dimension identities")]
    InvalidScope,
}

/// Enumerates an explicit source in iterator order and accounts for aliases.
pub fn enumerate_finite<I, M, F>(
    scope: DomainScope,
    declared_cardinality: u64,
    members: I,
    mut fingerprint: F,
) -> Result<FiniteEnumerationOutcome, FiniteEnumerationFailure>
where
    I: IntoIterator<Item = M>,
    F: FnMut(&M) -> Result<FiniteOccurrenceDecision, FiniteEnumerationFailure>,
{
    let mut accumulator = FiniteAccumulator::new(declared_cardinality);
    for member in members {
        accumulator.push(&fingerprint(&member)?)?;
    }
    accumulator.finish(scope)
}

fn update_len_prefixed(hasher: &mut Hasher, value: &[u8]) -> Result<(), FiniteEnumerationFailure> {
    let length = u64::try_from(value.len())
        .map_err(|_error| FiniteEnumerationFailure::ArithmeticOverflow)?;
    hasher.update(&length.to_be_bytes());
    hasher.update(value);
    Ok(())
}

/// Compatibility name for the manifest-owned deterministic sampling stratum.
pub type SamplingStratum = Stratum;

/// Realized deterministic sample accounting; this never yields a complete claim.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SampledEnumerationOutcome {
    scope: DomainScope,
    /// Strata in canonical order.
    strata: Vec<SamplingStratum>,
    /// Requested total count.
    requested_count: u64,
    /// Realized count.
    realized_count: u64,
    /// Rejected occurrences.
    rejected_count: u64,
    /// Digest of sampled values.
    sample_digest: CertificateDigest,
    /// Digest of exact accepted sample entries only.
    retained_projection_digest: super::certificate::CanonicalProjectionDigest,
}

impl SampledEnumerationOutcome {
    /// Returns the exact manifest constituent key.
    #[must_use]
    pub const fn scope(&self) -> &DomainScope {
        &self.scope
    }
    /// Returns the validated ordered sampling policy.
    #[must_use]
    pub fn strata(&self) -> &[SamplingStratum] {
        &self.strata
    }

    /// Returns requested, realized, and rejected counts.
    #[must_use]
    pub const fn counts(&self) -> (u64, u64, u64) {
        (
            self.requested_count,
            self.realized_count,
            self.rejected_count,
        )
    }

    /// Returns the canonical sample digest.
    #[must_use]
    pub const fn sample_digest(&self) -> &CertificateDigest {
        &self.sample_digest
    }

    /// Returns the canonical digest of realized accepted sample entries.
    #[must_use]
    pub const fn retained_projection_digest(
        &self,
    ) -> &super::certificate::CanonicalProjectionDigest {
        &self.retained_projection_digest
    }
}

/// Samples the first `requested_count` values in each declared stratum.
pub fn enumerate_stratified<T, I>(
    scope: DomainScope,
    strata: Vec<SamplingStratum>,
    values: I,
    mut canonical_bytes: impl FnMut(&T) -> Vec<u8>,
) -> Result<SampledEnumerationOutcome, FiniteEnumerationFailure>
where
    I: IntoIterator<Item = (String, T)>,
{
    let mut stratum_index = BTreeMap::new();
    for (index, stratum) in strata.iter().enumerate() {
        if stratum.identity.trim().is_empty()
            || stratum_index
                .insert(stratum.identity.as_str(), index)
                .is_some()
        {
            return Err(FiniteEnumerationFailure::InvalidStrata);
        }
    }
    if strata.is_empty() {
        return Err(FiniteEnumerationFailure::InvalidStrata);
    }
    let mut remaining = strata
        .iter()
        .map(|stratum| stratum.requested_count)
        .collect::<Vec<_>>();
    let mut requested_count = 0_u64;
    for stratum in &strata {
        requested_count = requested_count
            .checked_add(stratum.requested_count)
            .ok_or(FiniteEnumerationFailure::ArithmeticOverflow)?;
    }
    let mut ranked_values = values
        .into_iter()
        .map(|(identity, value)| {
            let bytes = canonical_bytes(&value);
            (identity, bytes)
        })
        .collect::<Vec<_>>();
    ranked_values.sort_unstable();
    let mut realized_count = 0_u64;
    let mut rejected_count = 0_u64;
    let mut hasher = Hasher::new();
    hasher.update(b"constraint-solver/sampled/v2");
    let mut projection = super::certificate::ProjectionDigestBuilder::new();
    let mut ordinal = 0_u64;
    for (identity, bytes) in ranked_values {
        hasher.update(&ordinal.to_be_bytes());
        ordinal = ordinal
            .checked_add(1)
            .ok_or(FiniteEnumerationFailure::ArithmeticOverflow)?;
        update_len_prefixed(&mut hasher, identity.as_bytes())?;
        update_len_prefixed(&mut hasher, &bytes)?;
        let Some(index) = stratum_index.get(identity.as_str()).copied() else {
            hasher.update(&[1]);
            update_len_prefixed(&mut hasher, b"unknown-stratum")?;
            rejected_count = rejected_count
                .checked_add(1)
                .ok_or(FiniteEnumerationFailure::ArithmeticOverflow)?;
            continue;
        };
        if remaining[index] == 0 {
            hasher.update(&[1]);
            update_len_prefixed(&mut hasher, b"stratum-quota-filled")?;
            rejected_count = rejected_count
                .checked_add(1)
                .ok_or(FiniteEnumerationFailure::ArithmeticOverflow)?;
            continue;
        }
        hasher.update(&[0]);
        remaining[index] -= 1;
        let mut entry = Vec::new();
        append_projection_part(&mut entry, identity.as_bytes());
        append_projection_part(&mut entry, &bytes);
        projection
            .push(&entry)
            .map_err(|_error| FiniteEnumerationFailure::ArithmeticOverflow)?;
        realized_count = realized_count
            .checked_add(1)
            .ok_or(FiniteEnumerationFailure::ArithmeticOverflow)?;
    }
    drop(stratum_index);
    Ok(SampledEnumerationOutcome {
        scope,
        strata,
        requested_count,
        realized_count,
        rejected_count,
        sample_digest: CertificateDigest::new(*hasher.finalize().as_bytes()),
        retained_projection_digest: projection.finish(),
    })
}

fn append_projection_part(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&(value.len() as u64).to_be_bytes());
    output.extend_from_slice(value);
}

/// Role requested from a finite symbolic backend.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SymbolicRequestRole {
    /// One optimum/infeasibility proof.
    ValueOracle,
    /// Every legal assignment/action projection.
    ExhaustiveTree,
}

/// Symbolic backend result; only the role-compatible variants can complete.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SymbolicBackendResult {
    /// Checked value-oracle optimum.
    ValueOptimality(SymbolicValueCertificate),
    /// Checked proof that the finite symbolic domain is empty.
    Infeasibility(SymbolicInfeasibilityCertificate),
    /// Checked exhaustive legal assignment set.
    AllLegalAssignments(SymbolicAllLegalAssignmentsCertificate),
    /// Backend did not provide a proof.
    Unknown,
    /// Backend stopped before a complete proof.
    Truncated,
}

/// Canonical half-open shard range over occurrence ordinals.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct ShardRange {
    /// Inclusive start.
    pub start: u64,
    /// Exclusive end.
    pub end: u64,
}

impl ShardRange {
    /// Validates a non-empty range.
    pub const fn new(start: u64, end: u64) -> Result<Self, ShardError> {
        if start >= end {
            Err(ShardError::InvalidRange)
        } else {
            Ok(Self { start, end })
        }
    }
}

/// Shard identity and merge failures.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum ShardError {
    /// Range is empty or reversed.
    #[error("shard range must be non-empty and ordered")]
    InvalidRange,
    /// Ranges overlap.
    #[error("shard ranges overlap")]
    Overlap,
    /// A shard is not part of the expected partition.
    #[error("shard is missing or outside the expected partition")]
    Missing,
    /// Same range was replayed with conflicting output.
    #[error("duplicate shard has conflicting output")]
    ConflictingDuplicate,
    /// Shards do not form an exact contiguous partition.
    #[error("shards must cover the full declared cardinality contiguously")]
    NonContiguous,
    /// Shard belongs to a different run.
    #[error("shard belongs to a different run")]
    StaleRun,
    /// Run identity could not be encoded.
    #[error("shard run identity is invalid")]
    InvalidRun,
}

/// Opaque same-run output for one canonical shard range.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShardOutput {
    run_digest: [u8; 32],
    range: ShardRange,
    decisions: Vec<FiniteOccurrenceDecision>,
}

impl ShardOutput {
    /// Binds one shard's exact decision count and run identity.
    pub fn new(
        run: &EnumerationRunIdentity,
        range: ShardRange,
        decisions: Vec<FiniteOccurrenceDecision>,
    ) -> Result<Self, ShardError> {
        let expected = range
            .end
            .checked_sub(range.start)
            .ok_or(ShardError::InvalidRange)?;
        if u64::try_from(decisions.len()).map_err(|_error| ShardError::InvalidRange)? != expected {
            return Err(ShardError::InvalidRange);
        }
        Ok(Self {
            run_digest: run.digest().map_err(|_error| ShardError::InvalidRun)?,
            range,
            decisions,
        })
    }
}

/// Idempotent canonical shard merger.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShardMerger {
    run_digest: [u8; 32],
    declared_cardinality: u64,
    scope: DomainScope,
    expected: Vec<ShardRange>,
    outputs: std::collections::BTreeMap<ShardRange, Vec<FiniteOccurrenceDecision>>,
}

impl ShardMerger {
    /// Creates a same-run merger for an exact contiguous full-cardinality partition.
    pub fn new(
        run: &EnumerationRunIdentity,
        mut expected: Vec<ShardRange>,
    ) -> Result<Self, ShardError> {
        expected.sort_unstable();
        if expected.first().is_none_or(|range| range.start != 0)
            || expected
                .windows(2)
                .any(|ranges| matches!(ranges, [left, right] if left.end != right.start))
            || expected
                .last()
                .is_none_or(|range| range.end != run.declared_cardinality())
        {
            return Err(ShardError::NonContiguous);
        }
        Ok(Self {
            run_digest: run.digest().map_err(|_error| ShardError::InvalidRun)?,
            declared_cardinality: run.declared_cardinality(),
            scope: run.scope().clone(),
            expected,
            outputs: std::collections::BTreeMap::new(),
        })
    }

    /// Merges a same-run shard and makes identical duplicate replay idempotent.
    pub fn merge(&mut self, output: ShardOutput) -> Result<(), ShardError> {
        if output.run_digest != self.run_digest {
            return Err(ShardError::StaleRun);
        }
        if !self.expected.contains(&output.range) {
            return Err(ShardError::Missing);
        }
        if let Some(previous) = self.outputs.get(&output.range) {
            if previous != &output.decisions {
                return Err(ShardError::ConflictingDuplicate);
            }
            return Ok(());
        }
        self.outputs.insert(output.range, output.decisions);
        Ok(())
    }

    /// Returns a canonical merged digest only when every expected shard is present.
    pub fn output_digest(&self) -> Result<CertificateDigest, ShardError> {
        if !self.is_complete() || self.outputs.len() != self.expected.len() {
            return Err(ShardError::Missing);
        }
        let mut accumulator = FiniteAccumulator::new(self.declared_cardinality);
        for range in &self.expected {
            for decision in self.outputs.get(range).ok_or(ShardError::Missing)? {
                accumulator
                    .push(decision)
                    .map_err(|_error| ShardError::InvalidRange)?;
            }
        }
        accumulator
            .finish(self.scope.clone())
            .map(|outcome| outcome.occurrence_digest)
            .map_err(|_error| ShardError::InvalidRange)
    }

    /// Returns whether every expected range has been merged exactly once.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.outputs.len() == self.expected.len()
    }
}
