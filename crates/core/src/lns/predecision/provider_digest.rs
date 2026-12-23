// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical digests for request-bound provider payloads.

use serde::Serialize;

use super::{PredecisionDomainDigest, PredecisionProviderRequestError};

pub(super) fn typed_digest<T: Serialize>(
    value: &T,
) -> Result<PredecisionDomainDigest, PredecisionProviderRequestError> {
    let bytes = serde_json::to_vec(value).map_err(|error| {
        PredecisionProviderRequestError::Serialization {
            message: error.to_string(),
        }
    })?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"constraint-solver/predecision-typed-request/v1");
    hasher.update(&bytes);
    Ok(PredecisionDomainDigest::from_bytes(
        *hasher.finalize().as_bytes(),
    ))
}

pub(super) fn request_digest<T: Serialize>(
    request: &T,
) -> Result<[u8; 32], PredecisionProviderRequestError> {
    let bytes = serde_json::to_vec(request).map_err(|error| {
        PredecisionProviderRequestError::Serialization {
            message: error.to_string(),
        }
    })?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"constraint-solver/predecision-request/v2");
    hasher.update(&bytes);
    Ok(*hasher.finalize().as_bytes())
}
