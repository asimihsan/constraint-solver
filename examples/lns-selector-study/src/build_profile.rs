// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::path::Path;

pub fn from_output_dir(output: &Path, package: &str) -> Option<String> {
    let mut names = output.ancestors().filter_map(Path::file_name);
    if names.next()? != "out" {
        return None;
    }
    let unit = names.next()?.to_str()?;
    let parent = names.next()?.to_str()?;
    match parent {
        // Current Cargo separates the package and compilation-unit hash.
        name if name == package && unit.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
            if names.next()? != "build" {
                return None;
            }
        }
        // Older Cargo uses one PACKAGE-HASH directory under build.
        "build"
            if unit
                .strip_prefix(package)
                .and_then(|suffix| suffix.strip_prefix('-'))
                .is_some_and(|hash| {
                    !hash.is_empty() && hash.bytes().all(|b| b.is_ascii_hexdigit())
                }) => {}
        _ => return None,
    }
    names.next()?.to_str().map(str::to_owned)
}
