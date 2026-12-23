// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Local contracts for production bit, closure-row and canonical-row bodies.

#[path = "../src/dag/operations.rs"]
mod operations;
#[path = "../src/lexicographic/selection.rs"]
mod selection;

use vstd::prelude::*;

verus! {
    fn vertex_mask(vertex: u32) -> (result: u64)
        requires vertex < 64,
        ensures result != 0,
    {
        let result = operations::vertex_mask!(verus_exec_expr, vertex);
        assert(result != 0) by (bit_vector)
            requires vertex < 64, result == 1u64 << vertex;
        result
    }

    fn update_row(vertex: usize, source: usize, row: u64, predecessor: u64, successors: u64) -> (result: u64)
        ensures
            vertex != source && row & predecessor == 0 ==> result == row,
            vertex == source ==> result == row | successors,
            result & row == row,
    {
        let result = operations::update_row!(verus_exec_expr, vertex, source, row, predecessor, successors);
        assert(result & row == row) by (bit_vector)
            requires result == row || result == row | successors;
        result
    }

    fn compare_rows(left: &[u64], right: &[u64]) -> (result: Option<bool>)
        requires left@.len() == right@.len(),
        ensures
            match result {
                None => forall|i: int| 0 <= i < left@.len() ==> #[trigger] left@[i] == right@[i],
                Some(less) => exists|i: int| 0 <= i < left@.len()
                    && left@[i] != right@[i]
                    && less == (left@[i] < right@[i])
                    && (forall|j: int| 0 <= j < i ==> #[trigger] left@[j] == right@[j]),
            },
    {
        selection::compare!(verus_exec_expr, left, right, index
            invariant
                index <= left@.len(),
                left@.len() == right@.len(),
                forall|i: int| 0 <= i < index ==> #[trigger] left@[i] == right@[i],
            decreases left@.len() - index,
        )
    }
}
