// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The one structure every comparison domain shares: what a destroy operator is
//! *for*.
//!
//! # Why this exists
//!
//! Destroy families are `destroy:{spec.id}`, and every domain names its own. All
//! 24 ids across the 8 domains are distinct and the tier protocols' generators
//! are disjoint, so a **family**-keyed prior tuned on Tier A cannot touch a
//! single Tier-B-D arm -- every lookup misses. That is pinned by
//! `tests/prior_transfer_contract.rs`, and it is why the naive gate study
//! ("tune per-domain priors on Tier A, validate on held-out tiers") would
//! measure plain `dirichlet-ts` with no prior and report a fake negative.
//!
//! But the *structure* is shared even though the identifiers are not: every
//! domain registers one greedy-targeted operator, one relatedness operator, and
//! exactly one uniform-random diversifier. That regularity is the only static
//! signal with any chance of crossing a tier boundary, so it is the key that
//! makes the gate question answerable.
//!
//! # This is a tuning-surface concept, not a mechanism concept
//!
//! Deliberately: `constraint-solver-core` knows nothing about archetypes, and
//! `DirichletPriorTable` gains no archetype tier. An archetype prior is a
//! **parameter vector the study proposes**, which
//! [`ArchetypePriors::expand_for`] compiles into an ordinary per-family table
//! for whichever domain is running.
//!
//! Keeping the shared priors in the study lets the solver retain independent
//! per-arm beliefs. The study decides whether arms in the same role should
//! share their initial belief.
//!
//! # Declared, not inferred
//!
//! Each domain states its operators' archetypes. Deriving them from a
//! `random-`/`worst-` name prefix would work today and silently rot: a renamed
//! operator would change what an offline study concluded without touching the
//! study, and the `targeted`/`related` split is not reliably visible in a name
//! (`segment` and `violating-option` are relatedness operators whose names say
//! nothing of the sort).

use std::fmt;

use serde::{Deserialize, Serialize};

/// What a destroy operator is *for*, shared across every comparison domain.
///
/// Three roles, because every domain in the corpus registers exactly one of
/// each. This is an observation about the corpus, checked by
/// `tests/prior_transfer_contract.rs`, not a taxonomy imposed on it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorArchetype {
    /// Frees the entities scoring worst on the objective: `worst-edges`,
    /// `max-overlap-rect`, `overloaded-machine`. Intensifies.
    Targeted,
    /// Frees a structurally related group: `related-requests`, `conflict-pair`,
    /// `segment`. Exploits problem structure rather than the score.
    Related,
    /// Frees a uniform-random subset: `random-cities`, `random-agents`.
    /// Diversifies, and is the one role every domain provably has.
    Random,
}

impl OperatorArchetype {
    /// Every archetype, in the canonical order a tuning surface indexes.
    ///
    /// Order is a contract: an offline study's parameter vector is positional,
    /// so reordering these would silently reinterpret every stored trial.
    pub const ALL: [Self; 3] = [Self::Targeted, Self::Related, Self::Random];

    /// Stable label for reports and tuning parameter names.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Targeted => "targeted",
            Self::Related => "related",
            Self::Random => "random",
        }
    }

    /// Index into a positional archetype parameter vector.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Targeted => 0,
            Self::Related => 1,
            Self::Random => 2,
        }
    }
}

impl fmt::Display for OperatorArchetype {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_unique_and_indices_match_declaration_order() {
        let labels: Vec<&str> = OperatorArchetype::ALL
            .iter()
            .map(|archetype| archetype.label())
            .collect();
        assert_eq!(
            labels,
            vec!["targeted", "related", "random"],
            "the order is a contract: a positional tuning vector depends on it"
        );
        for (position, archetype) in OperatorArchetype::ALL.into_iter().enumerate() {
            assert_eq!(
                archetype.index(),
                position,
                "{archetype} index must match its position in ALL"
            );
        }
    }
}
