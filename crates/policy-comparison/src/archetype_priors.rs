// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The tuning study proposes one prior per
//! [`OperatorArchetype`], compiled per domain into an ordinary
//! [`DirichletPriorTable`].
//!
//! # What this buys
//!
//! A family-keyed prior cannot cross a tier boundary -- no destroy family is
//! shared between Tier A and Tiers B-D, so every held-out lookup misses (pinned
//! by `tests/prior_transfer_contract.rs`). An archetype-keyed prior can, because
//! every domain registers one operator of each archetype. That is what turns the
//! gate question -- *does any static learned signal beat plain UCB on held-out
//! fixtures?* -- from vacuous into answerable: a study tunes three beliefs on
//! Tier A, and [`ArchetypePriors::expand_for`] re-points them at Tier-B-D's
//! differently-named operators.
//!
//! # It compiles down; it does not extend the mechanism
//!
//! `expand_for` emits a `DirichletPriorTable` keyed by the running domain's real
//! families. The solver learns nothing new: no archetype tier, no core change,
//! and every property of a prior is inherited unchanged -- pseudo-counts that
//! age out under decay, `alpha >= 1`, scale-freedom, and a zero vector that is
//! bit-identical to no prior at all.
//!
//! The direction matters. Archetype is a hypothesis *about* operators ("arms
//! with the same role should start from the same belief"); it is not a fact the
//! solver needs. Compiling it away keeps it falsifiable: if the gate study says
//! no, this module is deleted and nothing in `constraint-solver-core` moves.
//!
//! # Dimensionality
//!
//! 3 archetypes x 9 classes = 27 dimensions, against TPE's roughly 10-20
//! effective-dimension comfort zone -- so a study should still restrict itself
//! to the classes carrying real utility signal. The family alternative was 24
//! families x 9 = 216, which was never tunable regardless of transfer.

use constraint_solver_core::{DirichletClassPriors, DirichletPriorTable};

use crate::archetype::OperatorArchetype;
use crate::harness::ComparisonDomain;

/// One prior per archetype: the parameter vector an offline study proposes.
///
/// Positional, indexed by [`OperatorArchetype::index`], so
/// [`OperatorArchetype::ALL`]'s order is part of this type's contract.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ArchetypePriors {
    priors: [DirichletClassPriors; OperatorArchetype::ALL.len()],
}

impl ArchetypePriors {
    /// A surface that asserts nothing, and so expands to a table that is
    /// bit-identical to running with no priors at all.
    #[must_use]
    pub fn uniform() -> Self {
        Self::default()
    }

    /// Sets one archetype's prior.
    #[must_use]
    pub const fn with(
        mut self,
        archetype: OperatorArchetype,
        priors: DirichletClassPriors,
    ) -> Self {
        self.priors[archetype.index()] = priors;
        self
    }

    /// The prior proposed for `archetype`.
    #[must_use]
    pub const fn get(&self, archetype: OperatorArchetype) -> &DirichletClassPriors {
        &self.priors[archetype.index()]
    }

    /// True when no archetype is seeded, so expansion changes nothing.
    #[must_use]
    pub fn asserts_nothing(&self) -> bool {
        self.priors
            .iter()
            .all(DirichletClassPriors::asserts_nothing)
    }

    /// Compiles this surface into a prior table for `domain`'s actual operators.
    ///
    /// Each of the domain's operators contributes a **family** entry carrying its
    /// archetype's prior. Family rather than operator, because the claim being
    /// tested is about the role, and this domain names exactly one operator per
    /// role -- so the two tiers coincide here while the family tier stays the
    /// honest description of what is being asserted.
    ///
    /// A uniform surface expands to an empty table rather than a table of zero
    /// entries, so the no-signal arm of the study is bit-identical to today
    /// rather than merely equivalent to it. Without that, the study's control
    /// would differ from production by construction.
    #[must_use]
    pub fn expand_for(&self, domain: &impl ComparisonDomain) -> DirichletPriorTable {
        if self.asserts_nothing() {
            return DirichletPriorTable::uniform();
        }
        domain
            .operators()
            .into_iter()
            .fold(DirichletPriorTable::uniform(), |table, spec| {
                table.with_family(format!("destroy:{}", spec.id), *self.get(spec.archetype))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use constraint_solver_core::PRIOR_MILLI_PER_COUNT;

    use crate::{mapf, tsp};

    fn one_count_on(class_index: usize) -> DirichletClassPriors {
        let mut milli = [0_u64; 9];
        milli[class_index] = PRIOR_MILLI_PER_COUNT;
        DirichletClassPriors::new(milli).expect("one count is within the cap")
    }

    /// The property the whole study rests on: a surface tuned against one
    /// domain's operators re-points onto a different domain's differently-named
    /// operators. This is what a family-keyed prior provably cannot do.
    #[test]
    fn one_surface_transfers_across_domains_that_share_no_family() {
        let random_prior = one_count_on(0);
        let surface = ArchetypePriors::uniform().with(OperatorArchetype::Random, random_prior);

        let tier_a = surface.expand_for(&tsp::generate(1, 16));
        let tier_c = surface.expand_for(&mapf::generate(1, 16));

        let tsp_random = tsp::generate(1, 16)
            .operators()
            .into_iter()
            .find(|spec| spec.archetype == OperatorArchetype::Random)
            .expect("tsp has a diversifier");
        let mapf_random = mapf::generate(1, 16)
            .operators()
            .into_iter()
            .find(|spec| spec.archetype == OperatorArchetype::Random)
            .expect("mapf has a diversifier");

        assert_ne!(
            tsp_random.id, mapf_random.id,
            "the domains must name their diversifiers differently, or this proves nothing"
        );
        for (table, spec) in [(&tier_a, &tsp_random), (&tier_c, &mapf_random)] {
            let action = constraint_solver_core::LnsOperatorAction::new(
                format!("op:{}", spec.id),
                constraint_solver_core::DestroyOperatorKind::domain(format!("destroy:{}", spec.id)),
            );
            assert_eq!(
                table.for_action(&action),
                &random_prior,
                "one archetype surface must reach {} in both domains",
                spec.id
            );
        }
    }

    /// The study's control arm must be bit-identical to production, not merely
    /// equivalent: a table full of explicit zero entries would serialize
    /// differently and seed through a different code path.
    #[test]
    fn a_uniform_surface_expands_to_an_empty_table() {
        let table = ArchetypePriors::uniform().expand_for(&tsp::generate(1, 16));
        assert_eq!(
            table,
            DirichletPriorTable::uniform(),
            "the no-signal arm must be indistinguishable from no priors at all"
        );
        assert!(table.asserts_nothing());
    }

    #[test]
    fn each_archetype_reaches_only_its_own_operators() {
        let targeted = one_count_on(0);
        let surface = ArchetypePriors::uniform().with(OperatorArchetype::Targeted, targeted);
        let table = surface.expand_for(&tsp::generate(1, 16));

        for spec in tsp::generate(1, 16).operators() {
            let action = constraint_solver_core::LnsOperatorAction::new(
                format!("op:{}", spec.id),
                constraint_solver_core::DestroyOperatorKind::domain(format!("destroy:{}", spec.id)),
            );
            let expected = if spec.archetype == OperatorArchetype::Targeted {
                targeted
            } else {
                DirichletClassPriors::uniform()
            };
            assert_eq!(
                table.for_action(&action),
                &expected,
                "{} is {:?}",
                spec.id,
                spec.archetype
            );
        }
    }
}
