// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Collision-safe final changed-candidate identity allocation.

use std::collections::BTreeSet;

pub(super) fn allocate_changed_candidate_id(
    rank: u64,
    used: &mut BTreeSet<crate::RepairCandidateId>,
) -> crate::RepairCandidateId {
    let base = format!("refinement:final:{rank}");
    let mut collision = 0_u64;
    loop {
        let text = if collision == 0 {
            base.clone()
        } else {
            format!("{base}:{collision}")
        };
        let candidate = crate::RepairCandidateId::from(text);
        if used.insert(candidate.clone()) {
            return candidate;
        }
        collision = collision
            .checked_add(1)
            .expect("finite final candidate set cannot exhaust u64 collision suffixes");
    }
}
