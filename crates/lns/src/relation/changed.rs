// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::{error::Error, fmt};

/// A relation endpoint that names one changed decision and its exact values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedValue<D, V> {
    decision: D,
    before: V,
    after: V,
}

impl<D, V> ChangedValue<D, V> {
    /// Creates one value transition whose endpoints differ.
    ///
    /// The changed value does not accept a caller-authored position. Its
    /// authoritative position exists only after it is enumerated by
    /// [`super::OrderedValues`], where duplicate diagnostics derive positions
    /// from the retained domain order.
    pub fn try_new(decision: D, before: V, after: V) -> Result<Self, ChangedValueError<D, V>>
    where
        D: Eq,
        V: Eq,
    {
        if before == after {
            return Err(ChangedValueError::Unchanged {
                decision,
                before,
                after,
            });
        }
        Ok(Self {
            decision,
            before,
            after,
        })
    }

    /// Borrows the decision atom.
    pub fn decision(&self) -> &D {
        &self.decision
    }

    /// Borrows the value before the transition.
    pub fn before(&self) -> &V {
        &self.before
    }

    /// Borrows the value after the transition.
    pub fn after(&self) -> &V {
        &self.after
    }
}

/// A changed-value operand that did not actually change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangedValueError<D, V> {
    /// The same value was supplied before and after.
    Unchanged {
        /// The decision whose value was submitted.
        decision: D,
        /// The value before the purported transition.
        before: V,
        /// The value after the purported transition.
        after: V,
    },
}

#[expect(
    clippy::use_debug,
    reason = "generic decision/value operands may not implement Display"
)]
impl<D: fmt::Debug, V: fmt::Debug> fmt::Display for ChangedValueError<D, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unchanged {
                decision,
                before,
                after,
            } => write!(
                f,
                "changed value for decision {decision:?} retains {before:?} before and {after:?} after"
            ),
        }
    }
}

impl<D: fmt::Debug, V: fmt::Debug> Error for ChangedValueError<D, V> {}
