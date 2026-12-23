// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Compact field rendering shared by observability sinks.

use std::io;

use super::{ObservabilityField, ObservabilityLogLine};

/// Renders compact `key=value` pairs separated by spaces.
#[cfg(feature = "tracing")]
#[must_use]
pub(in crate::observability) fn field_pairs(fields: &[ObservabilityField]) -> String {
    let mut output = String::new();
    append_field_pairs(&mut output, fields);
    output
}

/// Renders one compact log line.
#[must_use]
pub(in crate::observability) fn log_line_text(line: &ObservabilityLogLine) -> String {
    let mut output = line.message.clone();
    if !line.fields.is_empty() {
        output.push(' ');
        append_field_pairs(&mut output, &line.fields);
    }
    output
}

/// Writes one compact log line to an I/O writer.
pub(in crate::observability) fn write_log_line(
    writer: &mut impl io::Write,
    line: &ObservabilityLogLine,
) -> io::Result<()> {
    writer.write_all(line.message.as_bytes())?;
    if !line.fields.is_empty() {
        writer.write_all(b" ")?;
        write_field_pairs_to_io(writer, &line.fields)?;
    }
    writer.write_all(b"\n")
}

fn append_field_pairs(output: &mut String, fields: &[ObservabilityField]) {
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            output.push(' ');
        }
        output.push_str(field.key.label());
        output.push('=');
        output.push_str(&field.value.label());
    }
}

fn write_field_pairs_to_io(
    writer: &mut impl io::Write,
    fields: &[ObservabilityField],
) -> io::Result<()> {
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            writer.write_all(b" ")?;
        }
        writer.write_all(field.key.label().as_bytes())?;
        writer.write_all(b"=")?;
        writer.write_all(field.value.label().as_bytes())?;
    }
    Ok(())
}
