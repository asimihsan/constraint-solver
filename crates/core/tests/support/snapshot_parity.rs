// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shared helpers for insta-backed native/browser canonical-byte parity.
//!
//! Native tests snapshot a whitespace-only pretty rendering of canonical JSON
//! bytes with insta. Browser WASM tests cannot write snapshot files, so they
//! `include_str!` the committed `.snap` file and compare its body against the
//! same rendering computed live in the browser. The pretty renderer inserts
//! whitespace only — token content and key order stay byte-faithful to the
//! canonical form, so equality here is as strong as comparing raw bytes.

#![expect(
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unreachable_pub,
    reason = "shared integration-test support fails loudly on malformed fixtures"
)]

/// Renders compact canonical JSON with newlines and indentation only.
///
/// Unlike a `serde_json::Value` round trip, this never reorders object keys,
/// so the output preserves the canonical byte-level token sequence.
pub fn pretty_json(bytes: &[u8]) -> String {
    let text = std::str::from_utf8(bytes).expect("canonical JSON is UTF-8");
    let mut out = String::with_capacity(text.len().saturating_mul(2));
    let mut indent = 0_usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut pending_newline = false;
    for ch in text.chars() {
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else {
                match ch {
                    '\\' => escaped = true,
                    '"' => in_string = false,
                    _ => {}
                }
            }
            continue;
        }
        match ch {
            '"' => {
                flush_line(&mut out, &mut pending_newline, indent);
                in_string = true;
                out.push(ch);
            }
            '{' | '[' => {
                flush_line(&mut out, &mut pending_newline, indent);
                out.push(ch);
                indent = indent.saturating_add(1);
                pending_newline = true;
            }
            '}' | ']' => {
                indent = indent.saturating_sub(1);
                // An immediately closed container renders compact ({} or []).
                if pending_newline {
                    pending_newline = false;
                } else {
                    out.push('\n');
                    for _unused in 0..indent {
                        out.push_str("  ");
                    }
                }
                out.push(ch);
            }
            ',' => {
                out.push(ch);
                pending_newline = true;
            }
            ':' => {
                out.push(ch);
                out.push(' ');
            }
            _ => {
                flush_line(&mut out, &mut pending_newline, indent);
                out.push(ch);
            }
        }
    }
    out
}

fn flush_line(out: &mut String, pending: &mut bool, indent: usize) {
    if *pending {
        *pending = false;
        out.push('\n');
        for _unused in 0..indent {
            out.push_str("  ");
        }
    }
}

/// Returns the body of an insta text snapshot file, without the YAML header.
pub fn snapshot_body(snap: &str) -> &str {
    let rest = snap
        .strip_prefix("---\n")
        .expect("insta snapshot begins with a YAML metadata block");
    let mut offset = 0_usize;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            let body_start = offset.saturating_add(line.len());
            return rest
                .get(body_start..)
                .expect("snapshot body follows header");
        }
        offset = offset.saturating_add(line.len());
    }
    panic!("insta snapshot metadata block is unterminated");
}

/// Asserts the committed snapshot body matches the live canonical rendering.
pub fn assert_snapshot_body_matches(snap_file: &str, live_pretty: &str) {
    assert_eq!(
        snapshot_body(snap_file).trim_end(),
        live_pretty.trim_end(),
        "committed insta snapshot diverges from live canonical rendering"
    );
}
