// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Contracts for the production mixed-radix carry and reset.

#[path = "../src/carry.rs"]
mod carry;

use vstd::prelude::*;

verus! {
    fn advance(ordinals: &mut [usize], sizes: &[usize], prefix: usize) -> (result: Option<usize>)
        requires
            old(ordinals)@.len() == sizes@.len(),
            prefix <= sizes@.len(),
            forall|i: int| 0 <= i < sizes@.len() ==> old(ordinals)@[i] < #[trigger] sizes@[i],
        ensures
            final(ordinals)@.len() == sizes@.len(),
            match result {
                Some(axis) =>
                    axis < prefix
                    && final(ordinals)@[axis as int] == old(ordinals)@[axis as int] + 1
                    && final(ordinals)@[axis as int] < sizes@[axis as int]
                    && (forall|i: int| 0 <= i < axis ==> #[trigger] final(ordinals)@[i] == old(ordinals)@[i])
                    && (forall|i: int| axis < i < sizes@.len() ==> #[trigger] final(ordinals)@[i] == 0)
                    && (forall|i: int| axis < i < prefix ==> old(ordinals)@[i] + 1 == #[trigger] sizes@[i]),
                None =>
                    (forall|i: int| 0 <= i < prefix ==> old(ordinals)@[i] + 1 == #[trigger] sizes@[i])
                    && (forall|i: int| 0 <= i < sizes@.len() ==> #[trigger] final(ordinals)@[i] == 0),
            },
    {
        carry::carry!(verus_exec_expr, ordinals, sizes, prefix, axis
            invariant
                axis <= sizes@.len(),
                prefix <= sizes@.len(),
                ordinals@.len() == sizes@.len(),
                old(ordinals)@.len() == sizes@.len(),
                forall|i: int| 0 <= i < axis ==> #[trigger] ordinals@[i] < #[trigger] sizes@[i],
                forall|i: int| 0 <= i < sizes@.len() ==> old(ordinals)@[i] < #[trigger] sizes@[i],
                forall|i: int| 0 <= i < axis ==> #[trigger] ordinals@[i] == old(ordinals)@[i],
                forall|i: int| axis <= i < sizes@.len() ==> #[trigger] ordinals@[i] == 0,
                forall|i: int| axis <= i < prefix ==> old(ordinals)@[i] + 1 == #[trigger] sizes@[i],
            decreases axis,
        )
    }
}
