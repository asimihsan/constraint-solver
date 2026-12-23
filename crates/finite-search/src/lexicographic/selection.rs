// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

macro_rules! compare {
    ($syntax:ident, $left:ident, $right:ident, $index:ident $($contracts:tt)*) => {
        $syntax! {{
            let mut $index = 0;
            while $index < $left.len() $($contracts)* {
                if $left[$index] < $right[$index] {
                    return Some(true);
                }
                if $left[$index] > $right[$index] {
                    return Some(false);
                }
                $index += 1;
            }
            None
        }}
    };
}

pub(super) use compare;
