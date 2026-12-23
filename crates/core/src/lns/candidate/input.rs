// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Trusted repair-batch request context.

use crate::{RepairBatch, RepairPoolOptions};

pub(in crate::lns) struct RepairBatchInput {
    batch: RepairBatch,
    requested_pool: RepairPoolOptions,
}

impl RepairBatchInput {
    pub(in crate::lns) const fn new(batch: RepairBatch, requested_pool: RepairPoolOptions) -> Self {
        Self {
            batch,
            requested_pool,
        }
    }

    pub(super) fn into_parts(self) -> (RepairBatch, RepairPoolOptions) {
        (self.batch, self.requested_pool)
    }
}
