// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Stable identifiers used by search memory and evidence.
//!
//! These public identifiers are shared, string-backed values: `Arc<str>`, so
//! cloning one is a refcount bump rather than an allocation. They remain
//! `Clone` and not `Copy`, because a refcount bump is still not free and the
//! sharing should stay visible at API, evidence, report, and serialization
//! boundaries.
//!
//! # Why `Arc<str>` (this reverses an earlier decision)
//!
//! This module previously wrapped `String` **deliberately**, arguing that
//! "duplicating a public ID may allocate, and that cost should stay visible"
//! so callers would be pushed toward small `Copy` handles in hot internals.
//! That was a forcing function, and it did not work: profiling put ID clones at
//! roughly 23% of solver allocation blocks. Nobody restructured around the
//! visible cost; they paid it. A design whose safety depends on everyone
//! noticing an invisible incentive is a design that loses to the first deadline.
//!
//! `Arc<str>` keeps every property the old rationale actually protected and
//! drops only the one that failed:
//!
//! - **Not `Copy`.** Sharing is still explicit at every boundary.
//! - **Immutable.** `Arc<str>` cannot be mutated in place, so an ID cannot
//!   change under a holder -- the same guarantee `String` gave by convention.
//! - **Identical wire shape.** With serde's `rc` feature, `Arc<T>` serializes as
//!   the inner value, so reports and goldens are byte-for-byte unchanged. That
//!   is this change's acceptance test, not an incidental nicety.
//! - **Identical ordering and hashing.** Derived `Ord`/`Hash` on `Arc<str>`
//!   delegate to `str`, so `BTreeMap` iteration order is unchanged -- which
//!   matters, because `dirichlet-ts/v1`'s bit-identical native/wasm contract
//!   depends on ordered iteration over ID-keyed maps.
//!
//! Note serde's `rc` feature does not deduplicate on deserialize: each ID read
//! from a report allocates once, as it did before. The win is on *clone*, which
//! is where the 23% lived.

use std::{
    borrow::{Borrow, Cow},
    fmt,
    sync::Arc,
};

use serde::{Deserialize, Serialize};

pub use deterministic_rng::RngStreamId;

macro_rules! stable_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
        pub struct $name(Arc<str>);

        impl $name {
            /// Creates an identifier from a stable string.
            ///
            /// Accepts anything convertible to `Arc<str>` -- `&str`, `String`,
            /// `Cow<str>` -- so `new(format!("..."))` still moves the buffer
            /// rather than copying it twice.
            #[must_use]
            pub fn new(value: impl Into<Arc<str>>) -> Self {
                Self(value.into())
            }

            /// Returns the stable string backing this identifier.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self::new(value)
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self::new(value)
            }
        }

        impl From<Cow<'_, str>> for $name {
            fn from(value: Cow<'_, str>) -> Self {
                Self::new(value)
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                self.as_str()
            }
        }

        impl Borrow<str> for $name {
            fn borrow(&self) -> &str {
                self.as_str()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(&self.0)
            }
        }
    };
}

stable_id!(EntityId, "Stable identifier for a domain entity.");
stable_id!(MoveKey, "Stable key describing a candidate move.");
stable_id!(
    FeatureKey,
    "Stable key for a score feature or search-memory feature."
);
stable_id!(ViolationKey, "Stable key for a diagnostic violation.");
stable_id!(RegionKey, "Stable key for an incrementally dirty region.");
stable_id!(
    SelectorId,
    "Stable key for a neighborhood selector or repair operator."
);
stable_id!(
    LnsOperatorId,
    "Stable identifier for one selectable LNS operator action."
);
stable_id!(
    RepairOperatorId,
    "Stable identifier for a solver-neutral repair operator family."
);
stable_id!(
    RepairConfigId,
    "Stable identifier for one solver-neutral repair configuration."
);
stable_id!(
    NeighborhoodSampleId,
    "Stable identifier for one sampled LNS neighborhood candidate."
);
stable_id!(
    NeighborhoodGraphId,
    "Stable identifier for a neighborhood relationship graph."
);
stable_id!(
    SourceLabel,
    "Stable label for a domain source stream that generated solver options."
);
stable_id!(
    StateFingerprint,
    "Stable domain-owned fingerprint for an accepted search state."
);
stable_id!(
    LnsArchiveDiversityKey,
    "Stable domain-owned diversity key for an archived LNS state."
);
stable_id!(
    RepairCandidateId,
    "Stable identifier for one repair candidate in a repair batch."
);
stable_id!(
    RepairAssignmentFingerprint,
    "Stable backend-neutral fingerprint for one scoped repair assignment."
);
stable_id!(
    AssignmentId,
    "Stable identifier for one checked assignment."
);
stable_id!(
    ModelSourceId,
    "Stable source identifier for normalized model provenance."
);
stable_id!(
    LnsAblationBudgetId,
    "Stable identifier for one LNS ablation budget contract."
);
stable_id!(
    OperatorRewardEventId,
    "Stable identifier for one adaptive LNS operator reward event."
);
stable_id!(
    ControllerObservationId,
    "Stable identifier for one adaptive-controller observation row."
);
stable_id!(
    ControllerActionSetFingerprint,
    "Stable fingerprint for the operator-action set visible to one controller observation."
);
stable_id!(
    CheckerContractId,
    "Stable identifier for one independent checker contract."
);
stable_id!(
    NumericUnit,
    "Stable unit label for numeric measurement encoding."
);
/// Appends one `|<len>:<value>` segment to a composite identity encoding.
///
/// Length-prefixing keeps the encoding injective: two identities agree only
/// when every part agrees. `pub` because identity encoders downstream (for
/// example controller-telemetry in `constraint-solver-core`) compose their
/// identities from the same segments.
pub fn push_len_prefixed_identity_part(encoded: &mut String, value: &str) {
    encoded.push('|');
    encoded.push_str(&value.len().to_string());
    encoded.push(':');
    encoded.push_str(value);
}
