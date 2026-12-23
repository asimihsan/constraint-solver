// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Open-closed evidence: namespaced fragments a bundle collects without knowing
//! what they are.
//!
//! # The problem this replaces
//!
//! Evidence used to be a *closed* set. The LNS decision sink is a callback over
//! one fixed event type, so a new participant with something to say had to
//! modify that type and every match on it. Downstream, the investigation bundle
//! enumerates its members in a fixed list for the same reason. Both are closed
//! for extension, which is backwards: the whole point of evidence is that new
//! participants appear.
//!
//! A [`EvidenceFragment`] is a namespaced, versioned, self-describing payload.
//! A collector stores fragments by namespace and never needs a variant for
//! each. Adding a participant adds a fragment; the bundle type does not change.
//!
//! # Why namespace collisions are an error
//!
//! Silently overwriting one participant's evidence with another's would produce
//! a bundle that looks complete and is missing a contributor -- the failure
//! mode this crate has already paid for once, where a backend could report
//! `undeclared` capabilities and ship. A collision is a construction-time
//! error, so the incomplete bundle cannot be built.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// One participant's self-describing evidence.
///
/// The payload is opaque to the collector on purpose: a collector that had to
/// understand each payload would be closed for extension again.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceFragment {
    /// Stable, globally unique key for the contributing participant.
    ///
    /// Owned on the wire while [`EvidenceNamespace`] stays `&'static str` at
    /// the declaration site: a namespace is fixed in the contributor's source,
    /// but a reader deserializing a bundle written by another revision has no
    /// static string to borrow from.
    pub namespace: String,
    /// Version of *this fragment's* payload shape, owned by the contributor.
    pub schema_version: u32,
    /// The contributor's evidence, already serialized.
    pub payload: serde_json::Value,
}

impl EvidenceFragment {
    /// Builds a fragment from a serializable payload.
    ///
    /// # Errors
    ///
    /// Returns [`EvidenceError::Payload`] when the payload cannot be
    /// serialized.
    pub fn new<T: Serialize>(
        namespace: EvidenceNamespace,
        schema_version: u32,
        payload: &T,
    ) -> Result<Self, EvidenceError> {
        Ok(Self {
            namespace: namespace.as_str().to_owned(),
            schema_version,
            payload: serde_json::to_value(payload).map_err(|error| EvidenceError::Payload {
                namespace: namespace.as_str().to_owned(),
                reason: format!("{error}"),
            })?,
        })
    }
}

/// A participant's stable evidence key.
///
/// A newtype rather than a bare string so a namespace cannot be spelled
/// inconsistently at two call sites -- the same reasoning as `FittedCost`.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct EvidenceNamespace(&'static str);

impl EvidenceNamespace {
    /// Declares a namespace. `const` so it is fixed at the contributor.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }

    /// The namespace as written.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

/// Anything that participates in a search and can account for what it did.
///
/// Under the `diagnostics` feature this is a supertrait of every participation
/// trait, so a participant that cannot account for itself does not compile.
///
/// # There is deliberately no default body
///
/// [`crate::CandidateSelectionBackend::capabilities`] shipped with a default
/// returning "undeclared", and the result was that a backend could participate
/// fully while declaring nothing -- silently, and while compiling. A required
/// method with a default is not a requirement; it is an opt-out with extra
/// steps. Implementors must write [`Self::contribute`].
pub trait EvidenceContributor {
    /// This contributor's stable namespace.
    fn evidence_namespace(&self) -> EvidenceNamespace;

    /// This contributor's evidence for the current run.
    ///
    /// # Errors
    ///
    /// Returns [`EvidenceError`] when the contributor's own state cannot be
    /// serialized.
    fn contribute(&self) -> Result<EvidenceFragment, EvidenceError>;
}

/// Collected fragments, at most one per namespace.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EvidenceFragments {
    fragments: BTreeMap<String, EvidenceFragment>,
}

impl EvidenceFragments {
    /// An empty collection.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            fragments: BTreeMap::new(),
        }
    }

    /// Adds one fragment.
    ///
    /// # Errors
    ///
    /// Returns [`EvidenceError::DuplicateNamespace`] if the namespace is
    /// already present. Overwriting would yield a bundle that looks complete
    /// while missing a contributor.
    pub fn insert(&mut self, fragment: EvidenceFragment) -> Result<(), EvidenceError> {
        let key = fragment.namespace.clone();
        if self.fragments.contains_key(&key) {
            return Err(EvidenceError::DuplicateNamespace { namespace: key });
        }
        self.fragments.insert(key, fragment);
        Ok(())
    }

    /// Collects from one contributor.
    ///
    /// # Errors
    ///
    /// Propagates the contributor's serialization failure or a namespace
    /// collision.
    pub fn collect_from<C: EvidenceContributor + ?Sized>(
        &mut self,
        contributor: &C,
    ) -> Result<(), EvidenceError> {
        self.insert(contributor.contribute()?)
    }

    /// Fragment for `namespace`, if collected.
    #[must_use]
    pub fn get(&self, namespace: EvidenceNamespace) -> Option<&EvidenceFragment> {
        self.fragments.get(namespace.as_str())
    }

    /// Namespaces present, in deterministic order.
    #[must_use]
    pub fn namespaces(&self) -> Vec<&str> {
        let mut out = Vec::with_capacity(self.fragments.len());
        out.extend(self.fragments.keys().map(String::as_str));
        out
    }

    /// Number of collected fragments.
    #[must_use]
    pub fn len(&self) -> usize {
        self.fragments.len()
    }

    /// Whether nothing was collected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.fragments.is_empty()
    }
}

/// Why evidence could not be collected.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum EvidenceError {
    /// Two contributors claimed the same namespace.
    #[error("two contributors claimed evidence namespace `{namespace}`")]
    DuplicateNamespace {
        /// The contested namespace.
        namespace: String,
    },
    /// A contributor's payload could not be serialized.
    #[error("evidence payload for `{namespace}` could not be serialized: {reason}")]
    Payload {
        /// The contributor's namespace.
        namespace: String,
        /// Underlying serializer message.
        reason: String,
    },
}

#[cfg(test)]
#[path = "evidence_fragment/tests.rs"]
mod tests;

/// Compile-time proof that this crate was built with `diagnostics`.
///
/// A consumer's own `diagnostics` feature is supposed to forward to this
/// crate's. Nothing in Cargo enforces that: deleting the forwarding edge is a
/// one-line change that still builds, and the result is a consumer that
/// believes evidence is mandatory while the bound that makes it mandatory was
/// never compiled. That is not hypothetical -- it was the state of this
/// workspace until the feature graph was traced by hand.
///
/// Consumers name this type inside their own `#[cfg(feature = "diagnostics")]`
/// block. If the forwarding is ever removed, the name stops resolving and the
/// build fails at the exact layer that made the false promise.
#[cfg(feature = "diagnostics")]
#[derive(Debug)]
pub struct DiagnosticsEnabled(());
