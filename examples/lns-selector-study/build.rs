// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Embeds the Cargo profile used to build the study binary.

#[path = "src/build_profile.rs"]
mod build_profile;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/build_profile.rs");
    println!("cargo:rerun-if-env-changed=OUT_DIR");

    let profile = std::env::var_os("OUT_DIR")
        .and_then(|out_dir| {
            build_profile::from_output_dir(std::path::Path::new(&out_dir), env!("CARGO_PKG_NAME"))
        })
        .unwrap_or_else(|| "unverified".to_owned());
    println!("cargo:rustc-env=SELECTOR_STUDY_BUILD_PROFILE={profile}");
}
