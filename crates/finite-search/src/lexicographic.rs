// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Strict lexicographic comparison for equally sized rows.

mod selection;

/// Rows with different widths cannot be compared as matching key tuples.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RowWidthMismatch {
    /// Width of the left row.
    pub left: usize,
    /// Width of the right row.
    pub right: usize,
}

/// Compare equally sized rows at their first difference.
///
/// `Some(true)` means left is less, `Some(false)` means greater, and `None`
/// means equal. This works with arbitrary ordered values; callers decide how
/// those values encode their domain's keys.
///
/// # Errors
/// Returns [`RowWidthMismatch`] if the rows have different widths.
pub fn compare_rows<T: Ord>(left: &[T], right: &[T]) -> Result<Option<bool>, RowWidthMismatch> {
    if left.len() != right.len() {
        return Err(RowWidthMismatch {
            left: left.len(),
            right: right.len(),
        });
    }
    Ok(compare_equal_rows(left, right))
}

fn compare_equal_rows<T: Ord>(left: &[T], right: &[T]) -> Option<bool> {
    macro_rules! rust_expression {
        ($expression:expr) => {
            $expression
        };
    }
    selection::compare!(rust_expression, left, right, index)
}
