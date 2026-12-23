// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

// Shared runtime/proof bodies for bit boundaries and closure-row selection.
macro_rules! vertex_mask {
    ($syntax:ident, $vertex:ident) => {
        $syntax! {{
            if $vertex < 64 {
                1_u64 << $vertex
            } else {
                0
            }
        }}
    };
}

macro_rules! update_row {
    ($syntax:ident, $vertex:ident, $source:ident, $row:ident, $predecessor:ident, $successors:ident) => {
        $syntax! {{
            if $vertex == $source || $row & $predecessor != 0 {
                $row | $successors
            } else {
                $row
            }
        }}
    };
}

pub(super) use {update_row, vertex_mask};
