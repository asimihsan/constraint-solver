// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Canonical lowercase SHA-256 text for existing evidence identities.

use sha2::{Digest as _, Sha256};

#[expect(
    clippy::redundant_pub_crate,
    reason = "the private digest helper is shared only across core crate modules"
)]
pub(crate) fn hex_digest(bytes: impl AsRef<[u8]>) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(64);
    for byte in Sha256::digest(bytes.as_ref()) {
        encoded.push(char::from(HEX[usize::from(byte >> 4_u8)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::hex_digest;

    #[test]
    fn standard_messages_keep_their_canonical_sha256_text() {
        assert_eq!(
            hex_digest(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "the empty message retains its standard SHA-256 identity"
        );
        assert_eq!(
            hex_digest(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "abc retains its standard SHA-256 identity"
        );
    }
}
