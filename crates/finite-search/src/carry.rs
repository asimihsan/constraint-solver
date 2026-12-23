// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

// The proof supplies loop contracts through optional tokens. Rust executes
// exactly the same carry and reset operations without those annotations.
macro_rules! carry {
    ($syntax:ident, $ordinals:ident, $sizes:ident, $prefix:ident, $axis:ident $($contracts:tt)*) => {
        $syntax! {{
            let mut $axis = $sizes.len();
            while $axis > 0 $($contracts)* {
                $axis -= 1;
                if $axis < $prefix {
                    let size = $sizes[$axis];
                    let next = $ordinals[$axis] + 1;
                    if next < size {
                        $ordinals[$axis] = next;
                        return Some($axis);
                    }
                }
                $ordinals[$axis] = 0;
            }
            None
        }}
    };
}

pub(super) use carry;
