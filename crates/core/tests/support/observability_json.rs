// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(dead_code, reason = "some importing test crates use only one helper")]
#![expect(
    clippy::panic,
    unreachable_pub,
    reason = "shared integration-test support exposes helpers per importing test crate"
)]

use serde::Serialize;

pub fn assert_stable_json_contains<T: Serialize>(value: &T, fragments: &[&str]) {
    let Ok(first) = serde_json::to_string(value) else {
        panic!("observability value should serialize to JSON");
    };
    let Ok(second) = serde_json::to_string(value) else {
        panic!("observability value should serialize to JSON again");
    };
    assert_eq!(first, second, "JSON serialization should be deterministic");
    for fragment in fragments {
        assert!(
            first.contains(fragment),
            "JSON should include expected fragment: {fragment}"
        );
    }
}

pub fn assert_stable_jsonl_contains<T: Serialize>(rows: &[T], fragments_by_line: &[(usize, &str)]) {
    let first = serialize_lines(rows);
    let second = serialize_lines(rows);
    assert_eq!(first, second, "JSONL serialization should be deterministic");
    for (line_index, fragment) in fragments_by_line {
        let Some(line) = first.get(*line_index) else {
            panic!("expected JSONL line {line_index}");
        };
        assert!(
            line.contains(fragment),
            "JSONL line {line_index} should include expected fragment: {fragment}"
        );
    }
}

fn serialize_lines<T: Serialize>(rows: &[T]) -> Vec<String> {
    rows.iter()
        .map(|row| {
            let Ok(line) = serde_json::to_string(row) else {
                panic!("observability row should serialize to JSON");
            };
            line
        })
        .collect()
}
