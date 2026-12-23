// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![allow(
    unreachable_pub,
    reason = "path-imported test support is public within each private integration-test module"
)]

use std::num::{NonZeroU32, NonZeroU64};

/// Returns the supplied nonzero `u64`, or one for a zero fixture input.
pub const fn non_zero_u64(value: u64) -> NonZeroU64 {
    match NonZeroU64::new(value) {
        Some(non_zero) => non_zero,
        None => NonZeroU64::MIN,
    }
}

/// Returns the supplied nonzero `u32`, or one for a zero fixture input.
pub const fn non_zero_u32(value: u32) -> NonZeroU32 {
    match NonZeroU32::new(value) {
        Some(non_zero) => non_zero,
        None => NonZeroU32::MIN,
    }
}
