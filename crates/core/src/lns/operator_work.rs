// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Checked deterministic draft-attempt metering for caller-defined roles.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Checked meter reset for one exact visit or input invocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DraftAttemptMeter {
    reset_identity: String,
    maximum: u64,
    requested: u64,
    reserved: u64,
    returned: u64,
}

impl DraftAttemptMeter {
    /// Creates a fresh invocation-local meter.
    #[must_use]
    pub fn new(reset_identity: impl Into<String>, maximum: u64) -> Self {
        Self {
            reset_identity: reset_identity.into(),
            maximum,
            requested: 0,
            reserved: 0,
            returned: 0,
        }
    }

    /// Reserves up to `requested` draft attempts using checked accounting.
    ///
    /// Reservations are exact: a request larger than the remaining allowance
    /// is rejected rather than silently truncated.
    pub fn reserve(&mut self, requested: u64) -> Result<u64, DraftAttemptMeterError> {
        self.requested = self
            .requested
            .checked_add(requested)
            .ok_or(DraftAttemptMeterError::ArithmeticOverflow)?;
        let remaining = self.maximum.saturating_sub(self.reserved);
        if requested > 0 && remaining == 0 {
            return Err(DraftAttemptMeterError::WorkExhausted);
        }
        if requested > remaining {
            return Err(DraftAttemptMeterError::OverReservation {
                requested,
                remaining,
            });
        }
        let granted = requested;
        self.reserved = self
            .reserved
            .checked_add(granted)
            .ok_or(DraftAttemptMeterError::ArithmeticOverflow)?;
        Ok(granted)
    }

    /// Records returned drafts, each consuming one previously reserved attempt.
    pub fn record_returned(&mut self, returned: u64) -> Result<(), DraftAttemptMeterError> {
        let updated = self
            .returned
            .checked_add(returned)
            .ok_or(DraftAttemptMeterError::ArithmeticOverflow)?;
        if updated > self.reserved {
            return Err(DraftAttemptMeterError::UnreservedDraft);
        }
        self.returned = updated;
        Ok(())
    }

    /// Finalizes typed accounting; reserved attempts without drafts are discarded.
    #[must_use]
    pub fn finish(self) -> DraftAttemptMeterEvidence {
        DraftAttemptMeterEvidence {
            reset_identity: self.reset_identity,
            maximum: self.maximum,
            requested: self.requested,
            reserved: self.reserved,
            returned: self.returned,
            discarded: self.reserved - self.returned,
            remaining: self.maximum - self.reserved,
            exhausted: self.reserved == self.maximum,
        }
    }
}

/// Invalid checked work-accounting operation.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DraftAttemptMeterError {
    /// No invocation-local allowance remains.
    #[error("operator draft-attempt allowance is exhausted")]
    WorkExhausted,
    /// An operator returned a draft without reserving its attempt.
    #[error("operator returned an unreserved draft")]
    UnreservedDraft,
    /// A reservation exceeded the exact remaining allowance.
    #[error("operator requested {requested} draft attempts with only {remaining} remaining")]
    OverReservation {
        /// Requested exact attempt count.
        requested: u64,
        /// Remaining exact allowance.
        remaining: u64,
    },
    /// Requested/reserved/returned arithmetic exceeded `u64`.
    #[error("operator draft-attempt accounting overflowed")]
    ArithmeticOverflow,
}

/// Exact invocation-local draft-attempt evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DraftAttemptMeterEvidence {
    /// Exact visit/input reset identity.
    pub reset_identity: String,
    /// Inclusive invocation maximum.
    pub maximum: u64,
    /// Total attempts requested by the operator.
    pub requested: u64,
    /// Total attempts granted by core.
    pub reserved: u64,
    /// Drafts returned against reservations.
    pub returned: u64,
    /// Reserved attempts that produced no returned draft.
    pub discarded: u64,
    /// Unreserved allowance at invocation completion.
    pub remaining: u64,
    /// Whether the inclusive maximum was fully reserved.
    pub exhausted: bool,
}
