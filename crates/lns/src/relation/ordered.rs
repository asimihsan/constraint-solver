// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::{error::Error, fmt};

/// An ordered set of domain values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderedValues<T> {
    values: Vec<T>,
}

impl<T: Eq + Clone> OrderedValues<T> {
    /// Retains one value without a fallible duplicate scan.
    #[must_use]
    pub fn singleton(value: T) -> Self {
        Self {
            values: vec![value],
        }
    }

    /// Retains `values` in caller order after rejecting duplicate values.
    ///
    /// Caller order is the semantic order of this domain: values are not
    /// sorted, normalized, or assigned a separate identity. Positions in
    /// validation errors are derived while this retained order is enumerated.
    pub fn try_new(values: Vec<T>) -> Result<Self, OrderedValuesError<T>> {
        for (duplicate_position, duplicate) in values.iter().enumerate() {
            if let Some(first_position) = values[..duplicate_position]
                .iter()
                .position(|value| value == duplicate)
            {
                return Err(OrderedValuesError::Duplicate {
                    value: duplicate.clone(),
                    first_position,
                    duplicate_position,
                });
            }
        }
        Ok(Self { values })
    }

    /// Borrows the values in their semantic order.
    pub fn as_slice(&self) -> &[T] {
        &self.values
    }

    /// Returns the number of retained values.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Returns whether no values were retained.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Returns the value at `position`, if present.
    pub fn get(&self, position: usize) -> Option<&T> {
        self.values.get(position)
    }

    /// Iterates over values in semantic order.
    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.values.iter()
    }
}

impl<T: Eq + Clone> TryFrom<Vec<T>> for OrderedValues<T> {
    type Error = OrderedValuesError<T>;

    fn try_from(values: Vec<T>) -> Result<Self, Self::Error> {
        Self::try_new(values)
    }
}

impl<T> IntoIterator for OrderedValues<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        self.values.into_iter()
    }
}

impl<'values, T> IntoIterator for &'values OrderedValues<T> {
    type Item = &'values T;
    type IntoIter = std::slice::Iter<'values, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.values.iter()
    }
}

/// A duplicate in an ordered domain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrderedValuesError<T> {
    /// The same value occurred at both positions.
    Duplicate {
        /// The repeated domain value.
        value: T,
        /// The position at which the value first occurred.
        first_position: usize,
        /// The later position that repeated the value.
        duplicate_position: usize,
    },
}

#[expect(
    clippy::use_debug,
    reason = "generic domain operands may not implement Display; diagnostics retain Debug operands"
)]
impl<T: fmt::Debug> fmt::Display for OrderedValuesError<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate {
                value,
                first_position,
                duplicate_position,
            } => write!(
                f,
                "ordered domain repeats {value:?}: positions {first_position} and {duplicate_position}"
            ),
        }
    }
}

impl<T: fmt::Debug> Error for OrderedValuesError<T> {}
