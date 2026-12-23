// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Small deterministic generator-only random stream.

pub(super) struct Stream(u64);

impl Stream {
    pub(super) const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    pub(super) fn bounded(&mut self, bound: u32) -> u32 {
        debug_assert!(bound > 0, "a bounded draw needs a positive bound");
        let remainder = self.next().checked_rem(u64::from(bound)).unwrap_or(0);
        u32::try_from(remainder).unwrap_or(0)
    }

    pub(super) fn below_per_mille(&mut self, probability: u32) -> bool {
        self.bounded(1_000) < probability
    }
}
