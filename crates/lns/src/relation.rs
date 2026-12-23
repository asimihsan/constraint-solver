// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exact, ordered relations between a requested repair and its realization.
//!
//! These values deliberately retain their domain objects. A relation is not
//! represented by an index, ordinal, serialized value, or other surrogate.
//! The validating constructors are the boundary at which duplicate and
//! out-of-domain facts become impossible in the retained representation.

mod changed;
mod edges;
mod ordered;
mod prefix;
mod realized;

pub use changed::{ChangedValue, ChangedValueError};
pub use edges::{RelationEdge, RelationEdges, RelationEdgesError};
pub use ordered::{OrderedValues, OrderedValuesError};
pub use prefix::{
    CandidateRelationsCompletionError, CandidateRelationsCompletionResult,
    CandidateRelationsPrefix, CandidateRelationsPrefixError,
};
pub use realized::{CandidateRelations, CandidateRelationsError};
