// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Objective validation helpers.

use crate::{CandidateRef, EntityId};

use super::ir::VariableDecl;
use super::maps::ModelEntityRef;

pub(in crate::model) fn domain_representatives(variable: &VariableDecl) -> Vec<i64> {
    match variable {
        VariableDecl::Bool { .. } => vec![0, 1],
        VariableDecl::BoundedInteger { lower, upper, .. } if lower <= upper => {
            if lower == upper {
                vec![*lower]
            } else {
                vec![*lower, *upper]
            }
        }
        VariableDecl::BoundedInteger { .. } => Vec::new(),
        VariableDecl::EnumeratedInteger { values, .. } => values.clone(),
    }
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "the exact-model sibling reuses this checked numeric primitive"
)]
pub(crate) fn checked_abs_distance(left: i64, right: i64) -> Option<i64> {
    let difference = i128::from(left) - i128::from(right);
    i64::try_from(difference.abs()).ok()
}

pub(in crate::model) fn candidate_tuple_entity_ids(candidates: &[CandidateRef]) -> Vec<EntityId> {
    candidates
        .iter()
        .flat_map(|candidate| ModelEntityRef::from(candidate.clone()).entity_ids())
        .collect()
}
