// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Propagation-based exact-one pair-conflict candidate selection.

/// Heap-profiling allocator, installed only for this crate's unit tests.
///
/// The law in `engine/search_tests.rs` asserts that a supported arc revision
/// allocates *nothing*, which is a claim only a counter can keep: a wall-clock
/// benchmark says the path got faster, not that the allocation is gone, and the
/// next change that reintroduces one reads as noise. `dhat`'s allocator is used
/// rather than a hand-written one because this workspace forbids unsafe code
/// and a `GlobalAlloc` implementation cannot be written without it.
#[cfg(all(test, not(target_arch = "wasm32")))]
#[global_allocator]
static HEAP_PROFILER: dhat::Alloc = dhat::Alloc;

mod backend;
pub mod boolean_clauses;
mod capability;
#[cfg(feature = "search-study")]
pub mod component_prefix_study;
mod domain_mask;
mod engine;
mod learning;
#[cfg(feature = "search-study")]
pub mod mac_support_study;
pub mod preparation;
mod report;
pub mod state;

pub use backend::{
    ConfiguredConflictGraphCandidateSelectionBackend, ConflictGraphCandidateSelectionBackend,
    InferencePolicy, InstrumentedCandidateSelectionOutcome,
};
pub use capability::{BACKEND_NAME, BACKEND_SLOT, capabilities};
#[cfg(feature = "search-study")]
pub use engine::{branching_study, rank_bound_study};
pub use learning::{
    LearnedNogoodClause, LearnedNogoodPolicy, LearnedNogoodStatistics, LearnedNogoodWork,
    NogoodSizeBound,
};
pub use preparation::{PrepareError, PrepareOutcome, PreparedConflictGraph};
pub use state::{DomainState, DomainStateKind};
