// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Authenticated work-limited tree execution by canonical root replay.

use blake3::Hasher;
use serde::Serialize;

use super::TreeExpansionError;

mod checkpoint;
mod finalization;
mod replay;
mod runner;
mod types;

pub use checkpoint::TreeReplayCheckpoint;
pub(in crate::domain_enumeration::tree) use replay::replay_path;
pub(in crate::domain_enumeration::tree) use runner::validate_root;
pub use runner::{resume_tree_until, run_tree_until};
pub use types::{
    DeterministicTreeRunReport, TreeDomainRun, TreeProofCursor, TreeRunDisposition, TreeRunIdentity,
};

pub(super) fn digest_serialized(
    domain: &[u8],
    value: &impl Serialize,
) -> Result<[u8; 32], TreeExpansionError> {
    let bytes = serde_json::to_vec(value).map_err(|error| replay_error(&error.to_string()))?;
    let mut hasher = Hasher::new();
    hasher.update(domain);
    hasher.update(&bytes);
    Ok(*hasher.finalize().as_bytes())
}

pub(super) fn replay_error(message: &str) -> TreeExpansionError {
    TreeExpansionError::ReplayEvidence {
        message: message.to_owned(),
    }
}

pub(super) fn check_work(used: u64, available: u64) -> Result<(), TreeExpansionError> {
    if used > available {
        Err(replay_error("node-domain runner exceeded its work limit"))
    } else {
        Ok(())
    }
}
