// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Version-checked decision-stream decoding.

use super::{LNS_DECISION_STREAM_SCHEMA_VERSION, LnsDecisionStream};
use crate::lns::LnsEnvelopeDecodeError;

pub(super) fn decode(bytes: &[u8]) -> Result<LnsDecisionStream, LnsEnvelopeDecodeError> {
    let stream: LnsDecisionStream = crate::lns::decode_exact_schema(
        bytes,
        "lns-decision-stream",
        LNS_DECISION_STREAM_SCHEMA_VERSION,
    )?;
    stream.validate().map_err(
        |source| LnsEnvelopeDecodeError::InvalidDecisionStreamAuthority {
            source: Box::new(source),
        },
    )?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_rejected_before_authority_payload_decoding() {
        let error = decode(br#"{"schema_version":12,"events":{"not":"a stream"}}"#)
            .expect_err("stale version");
        assert_eq!(
            error,
            LnsEnvelopeDecodeError::UnsupportedVersion {
                envelope: "lns-decision-stream",
                expected: LNS_DECISION_STREAM_SCHEMA_VERSION,
                actual: 12,
            }
        );
    }
}
