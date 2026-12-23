// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Deterministic archive-selection cursor updates.

pub(super) const fn normalize_cursor(cursor: &mut usize, len: usize) {
    while *cursor >= len {
        *cursor = cursor.saturating_sub(len);
    }
}

pub(super) const fn advance_cursor(cursor: &mut usize, len: usize) {
    *cursor = cursor.saturating_add(1);
    if *cursor >= len {
        *cursor = 0;
    }
}
