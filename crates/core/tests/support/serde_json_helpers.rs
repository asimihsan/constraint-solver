// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared serde JSON helpers for contract tests.

use serde_json::Value;

/// Removes a key that the test fixture expects to be present on a JSON object.
pub fn remove_required_object_key(value: &mut Value, key: &str) -> bool {
    let Some(object) = value.as_object_mut() else {
        return false;
    };
    object.remove(key).is_some()
}
