// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical symbolic-proof digest helpers.

use blake3::Hasher;
use serde::Serialize;

use crate::domain_enumeration::CertificateDigest;

use super::SymbolicRequestValidationError;

pub(super) fn digest_serialized(
    domain: &[u8],
    value: &(impl Serialize + ?Sized),
) -> Result<CertificateDigest, SymbolicRequestValidationError> {
    let encoded = serde_json::to_vec(value).map_err(|error| {
        SymbolicRequestValidationError::Serialization {
            message: error.to_string(),
        }
    })?;
    let mut hasher = Hasher::new();
    hasher.update(domain);
    hasher.update(&encoded);
    Ok(CertificateDigest::new(*hasher.finalize().as_bytes()))
}

pub(super) fn hex_digest(digest: CertificateDigest) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(64);
    for byte in digest.as_bytes() {
        encoded.push(char::from(HEX[usize::from(*byte >> 4_u8)]));
        encoded.push(char::from(HEX[usize::from(*byte & 0x0f)]));
    }
    encoded
}
