// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![expect(
    unreachable_pub,
    reason = "shared integration-test support is imported by sibling test crates"
)]

/// Deterministic mixed-radix index enumerator for tiny exhaustive test oracles.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExhaustiveIndexAssignments {
    cardinalities: Vec<usize>,
    indexes: Vec<usize>,
    started: bool,
    done: bool,
}

impl ExhaustiveIndexAssignments {
    pub fn new(cardinalities: Vec<usize>) -> Self {
        let done = cardinalities.contains(&0);
        let indexes = vec![0; cardinalities.len()];
        Self {
            cardinalities,
            indexes,
            started: false,
            done,
        }
    }

    pub fn next(&mut self) -> Option<&[usize]> {
        if self.done {
            return None;
        }
        if self.started {
            self.advance();
        } else {
            self.started = true;
        }
        (!self.done).then_some(&self.indexes)
    }

    fn advance(&mut self) {
        for (index, cardinality) in self.indexes.iter_mut().zip(&self.cardinalities).rev() {
            *index += 1;
            if *index < *cardinality {
                return;
            }
            *index = 0;
        }
        self.done = true;
    }
}
