// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Dense logical transition facts retained for contradiction replay.

#![allow(
    clippy::redundant_pub_crate,
    reason = "the parent state module owns and re-exports these private facts"
)]

use constraint_solver_model::candidate_selection::backend_index::{CandidateKey, ItemKey};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DenseLogicalTransition {
    Decision {
        selected: CandidateKey,
    },
    ExactOneElimination {
        selected: CandidateKey,
        removed: CandidateKey,
    },
    PairConflictElimination {
        selected: CandidateKey,
        removed: CandidateKey,
    },
    NoSupportElimination {
        removed: CandidateKey,
        support_item: ItemKey,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DenseContradiction {
    pub(crate) contradicted_item: usize,
    pub(crate) first_transition: DenseLogicalTransition,
    pub(crate) remaining_transitions: Vec<DenseLogicalTransition>,
}
