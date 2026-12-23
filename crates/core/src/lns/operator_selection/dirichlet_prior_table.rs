// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Which arm gets which [`DirichletClassPriors`]: a three-tier lookup.
//!
//! [`DirichletClassPriors`] answers "what does a fresh arm believe about the
//! nine outcome classes"; this answers "*which* fresh arm". Without it a prior
//! is necessarily symmetric across arms, and a symmetric prior cannot say
//! "operator X tends to be better" -- it seeds every arm with the same counts,
//! so it only narrows every posterior equally. That is a global exploration-rate
//! knob, which is a real thing but not a domain hint, and no amount of offline
//! tuning turns one into the other.
//!
//! # The tiers, most specific first
//!
//! 1. **Operator** ([`LnsOperatorId`]) -- the exact arm.
//! 2. **Destroy family** ([`DestroyOperatorKind::family_id`]) -- every arm whose
//!    action destroys that way.
//! 3. **Default** -- everything else.
//!
//! Most specific wins. An empty table asserts nothing and is bit-identical to no
//! table at all.
//!
//! # Why the operator tier exists (a correction)
//!
//! This type shipped briefly with **only** the family tier, justified by the
//! claim that reward credit joins on the destroy family, so a family-keyed prior
//! would seed exactly the partition the evidence later updates. **That claim was
//! false**, and it is worth stating plainly because the design was built on it.
//!
//! `dirichlet-ts/v1` credit is **per action**: `credit_dirichlet_outcome` updates
//! the single slot found by the selected `operator_id`, and the Dirichlet
//! selectors deliberately reject the ledger-summary path where credit can match
//! by family. `LnsOperatorReward::destroy_family` is a *descriptive column* on a
//! credit row -- it sits beside `repair_operator_id`, `repair_config_id` and
//! `selector_id`, and destroy is not privileged among them. So evidence accrues
//! per operator while a family prior seeds many arms at once.
//!
//! That is not fatal, but it is a different thing than was claimed, and
//! family-only keying could not express the task's actual goal. An action is
//! destroy x repair-operator x repair-config x size-bucket x severity x mode x
//! budget x pool; two actions can share a destroy family and differ only in
//! repair, and family-only keying gives them byte-identical priors. Whether
//! repair or destroy dominates an operator's outcome profile is an empirical
//! question nobody has answered, so the mechanism must not decide it in advance.
//!
//! # What the family tier is actually for
//!
//! It survives as a deliberate **coarser pooling tier**, which is a hierarchical
//! prior: operators sharing a family start from the family's belief and then
//! learn individually from their own evidence. Priors seed a coarser partition
//! than the evidence updates *on purpose* -- that is what pooling means, and it
//! is the tier's value: a family prior transfers to portfolios that reuse the
//! family, which a per-operator prior cannot.
//!
//! Dimensionality belongs to the **tuning surface, not this type**. The offline
//! tuner spends one dimension per class per key and TPE degrades past roughly
//! 10-20 effective dimensions, so a study should expose few keys -- usually the
//! family tier, occasionally a named operator. Encoding that budget in the data
//! model is what produced the family-only design; the mechanism's job is to be
//! able to express the hypothesis, and the study's job is to stay small.
//!
//! # Examples
//!
//! Two actions in one destroy family, differing only in repair, can disagree --
//! the case family-only keying could not represent:
//!
//! ```
//! use constraint_solver_core::{
//!     DestroyOperatorKind, DirichletClassPriors, DirichletPriorTable, LnsOperatorAction,
//!     PRIOR_MILLI_PER_COUNT,
//! };
//!
//! let mut milli = [0_u64; 9];
//! milli[0] = PRIOR_MILLI_PER_COUNT / 4;
//! let favoured = DirichletClassPriors::new(milli)?;
//!
//! let table = DirichletPriorTable::uniform().with_operator("op:compound-a", favoured);
//!
//! let mut a = LnsOperatorAction::new("op:compound-a", DestroyOperatorKind::domain("destroy:compound"));
//! a.repair_config_id = "repair-config:a".into();
//! let mut b = LnsOperatorAction::new("op:compound-b", DestroyOperatorKind::domain("destroy:compound"));
//! b.repair_config_id = "repair-config:b".into();
//!
//! assert_eq!(table.for_action(&a), &favoured);
//! assert!(table.for_action(&b).asserts_nothing());
//! # Ok::<(), constraint_solver_core::DirichletPriorError>(())
//! ```
//!
//! The default asserts nothing about anything, and so is bit-identical to no
//! table at all:
//!
//! ```
//! use constraint_solver_core::DirichletPriorTable;
//!
//! assert!(DirichletPriorTable::uniform().asserts_nothing());
//! ```

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::dirichlet_prior::DirichletClassPriors;
use super::model::LnsOperatorAction;
use crate::ids::{LnsOperatorId, SelectorId};

/// Per-destroy-family prior pseudo-counts, with a fallback for unlisted
/// families.
///
/// # Determinism
///
/// The map is a [`BTreeMap`], not a `HashMap`, and that is a contract rather
/// than a preference. `dirichlet-ts/v1` promises bit-identical output between
/// native and browser-wasm; a `HashMap`'s iteration order is unspecified and
/// seed-dependent, so any iteration over it -- serializing the config,
/// canonicalizing it for a report, hashing it into a run ID -- could differ
/// across targets and turn a "same config" claim into a lie. Ordered iteration
/// costs nothing here (the map is tiny and read at registration) and removes
/// the hazard entirely rather than relying on nobody ever iterating it.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirichletPriorTable {
    /// Prior for actions matching no more specific tier.
    #[serde(default, skip_serializing_if = "DirichletClassPriors::asserts_nothing")]
    default: DirichletClassPriors,
    /// Per-family overrides, keyed by [`DestroyOperatorKind::family_id`].
    ///
    /// [`DestroyOperatorKind::family_id`]: super::model::DestroyOperatorKind::family_id
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    by_family: BTreeMap<SelectorId, DirichletClassPriors>,
    /// Per-operator overrides, keyed by [`LnsOperatorAction::operator_id`], and
    /// the most specific tier: this is the one that matches the partition
    /// `dirichlet-ts/v1` actually credits.
    ///
    /// [`LnsOperatorAction::operator_id`]: super::model::LnsOperatorAction::operator_id
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    by_operator: BTreeMap<LnsOperatorId, DirichletClassPriors>,
}

impl DirichletPriorTable {
    /// A table that asserts nothing about any family.
    ///
    /// Every lookup returns a zero prior, so every arm is seeded exactly as it
    /// is today. This is the default, and it is bit-identical rather than
    /// merely equivalent.
    #[must_use]
    pub fn uniform() -> Self {
        Self::default()
    }

    /// Sets the prior for actions matching no more specific tier.
    #[must_use]
    pub const fn with_default(mut self, default: DirichletClassPriors) -> Self {
        self.default = default;
        self
    }

    /// Sets the prior for one destroy family, replacing any existing entry.
    ///
    /// This is the pooling tier: every action destroying this way starts from
    /// the same belief, then learns individually. An operator entry overrides
    /// it.
    #[must_use]
    pub fn with_family(
        mut self,
        family: impl Into<SelectorId>,
        priors: DirichletClassPriors,
    ) -> Self {
        self.by_family.insert(family.into(), priors);
        self
    }

    /// Sets the prior for one operator, replacing any existing entry.
    ///
    /// The most specific tier, and the only one that can distinguish two
    /// actions sharing a destroy family -- which is what "operator X tends to
    /// be better" requires.
    #[must_use]
    pub fn with_operator(
        mut self,
        operator: impl Into<LnsOperatorId>,
        priors: DirichletClassPriors,
    ) -> Self {
        self.by_operator.insert(operator.into(), priors);
        self
    }

    /// The prior a fresh arm for `action` is seeded with: operator, then destroy
    /// family, then the default.
    ///
    /// Most specific wins, and each tier falls back rather than merging: a prior
    /// is a belief about the whole nine-class distribution, so combining two
    /// would invent a belief no one authored.
    #[must_use]
    pub fn for_action(&self, action: &LnsOperatorAction) -> &DirichletClassPriors {
        self.by_operator
            .get(&action.operator_id)
            .or_else(|| self.by_family.get(action.destroy.family_id()))
            .unwrap_or(&self.default)
    }

    /// The prior for actions matching no more specific tier.
    #[must_use]
    pub const fn default_priors(&self) -> &DirichletClassPriors {
        &self.default
    }

    /// Per-family overrides in deterministic family order.
    pub fn family_entries(&self) -> impl Iterator<Item = (&SelectorId, &DirichletClassPriors)> {
        self.by_family.iter()
    }

    /// Per-operator overrides in deterministic operator order.
    pub fn operator_entries(
        &self,
    ) -> impl Iterator<Item = (&LnsOperatorId, &DirichletClassPriors)> {
        self.by_operator.iter()
    }

    /// True when no tier is seeded with anything -- so the table leaves behavior
    /// unchanged.
    #[must_use]
    pub fn asserts_nothing(&self) -> bool {
        self.default.asserts_nothing()
            && self
                .by_family
                .values()
                .chain(self.by_operator.values())
                .all(DirichletClassPriors::asserts_nothing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::UCB_COUNT_SCALE_Q32 as ONE_Q32;
    use crate::lns::operator_selection::dirichlet_prior::PRIOR_MILLI_PER_COUNT;
    use crate::lns::operator_selection::model::DestroyOperatorKind;

    fn one_count_on(class_index: usize) -> DirichletClassPriors {
        let mut milli = [0_u64; super::super::dirichlet_ts::DIRICHLET_TS_CLASS_COUNT];
        milli[class_index] = PRIOR_MILLI_PER_COUNT;
        DirichletClassPriors::new(milli).expect("one whole count is far below the cap")
    }

    /// Two actions sharing a destroy family, differing only in repair -- modelled
    /// on the portfolio shape already in `lns_operator_selection_contracts.rs`.
    fn compound(operator_id: &str, repair_config: &str) -> LnsOperatorAction {
        let mut action =
            LnsOperatorAction::new(operator_id, DestroyOperatorKind::domain("destroy:compound"));
        action.repair_config_id = repair_config.into();
        action
    }

    /// THE property the operator tier exists for, and the one family-only keying
    /// could not express: two actions in one destroy family must be able to
    /// disagree. Against family-only keying these were byte-identical.
    #[test]
    fn two_operators_in_one_destroy_family_can_disagree() {
        let favoured = compound("op:compound-a", "repair-config:a");
        let sibling = compound("op:compound-b", "repair-config:b");
        let table = DirichletPriorTable::uniform().with_operator("op:compound-a", one_count_on(0));

        assert_ne!(table.for_action(&favoured), table.for_action(&sibling));
        assert_eq!(table.for_action(&favoured).seed_counts_q32()[0], ONE_Q32);
        assert_eq!(table.for_action(&sibling).seed_counts_q32()[0], 0);
    }

    #[test]
    fn an_operator_entry_beats_its_family_entry() {
        let action = compound("op:compound-a", "repair-config:a");
        let operator_prior = one_count_on(0);
        let table = DirichletPriorTable::uniform()
            .with_default(one_count_on(2))
            .with_family("destroy:compound", one_count_on(1))
            .with_operator("op:compound-a", operator_prior);

        assert_eq!(
            table.for_action(&action),
            &operator_prior,
            "most specific tier must win"
        );
    }

    #[test]
    fn a_family_entry_applies_when_the_operator_is_unlisted() {
        let family_prior = one_count_on(1);
        let table = DirichletPriorTable::uniform()
            .with_default(one_count_on(2))
            .with_family("destroy:compound", family_prior)
            .with_operator("op:somebody-else", one_count_on(0));

        assert_eq!(
            table.for_action(&compound("op:compound-a", "repair-config:a")),
            &family_prior,
            "the pooling tier applies to every action destroying this way"
        );
    }

    #[test]
    fn the_default_applies_when_neither_tier_lists_the_action() {
        let fallback = one_count_on(2);
        let table = DirichletPriorTable::uniform()
            .with_default(fallback)
            .with_family("destroy:graph-shatter", one_count_on(0))
            .with_operator("op:somebody-else", one_count_on(1));

        let action = LnsOperatorAction::new(
            "op:unlisted",
            DestroyOperatorKind::domain("destroy:anything"),
        );
        assert_eq!(table.for_action(&action), &fallback);
    }

    #[test]
    fn a_table_asserting_nothing_is_reported_as_such() {
        assert!(DirichletPriorTable::uniform().asserts_nothing());
        assert!(
            DirichletPriorTable::uniform()
                .with_family("destroy:x", DirichletClassPriors::uniform())
                .with_operator("op:x", DirichletClassPriors::uniform())
                .asserts_nothing(),
            "listed entries carrying zero priors still assert nothing"
        );
        assert!(
            !DirichletPriorTable::uniform()
                .with_family("destroy:x", one_count_on(0))
                .asserts_nothing()
        );
        assert!(
            !DirichletPriorTable::uniform()
                .with_operator("op:x", one_count_on(0))
                .asserts_nothing(),
            "the operator tier counts too, or an operator-only table looks empty"
        );
        assert!(
            !DirichletPriorTable::uniform()
                .with_default(one_count_on(0))
                .asserts_nothing(),
            "a default prior seeds every unlisted arm, so it plainly asserts something"
        );
    }

    /// Guards the [`BTreeMap`] contract on BOTH maps: iteration must follow key
    /// order, not insertion order, or a config could serialize differently on
    /// two targets that agree on its contents.
    #[test]
    fn entries_iterate_in_key_order_not_insertion_order() {
        let table = DirichletPriorTable::uniform()
            .with_family("destroy:zzz", one_count_on(0))
            .with_family("destroy:aaa", one_count_on(1))
            .with_operator("op:zzz", one_count_on(0))
            .with_operator("op:aaa", one_count_on(1));

        let families: Vec<&str> = table
            .family_entries()
            .map(|(family, _)| family.as_str())
            .collect();
        assert_eq!(families, vec!["destroy:aaa", "destroy:zzz"]);
        let operators: Vec<&str> = table
            .operator_entries()
            .map(|(operator, _)| operator.as_str())
            .collect();
        assert_eq!(operators, vec!["op:aaa", "op:zzz"]);
    }

    #[test]
    fn a_table_round_trips_through_serde_preserving_lookups() {
        let table = DirichletPriorTable::uniform()
            .with_default(one_count_on(2))
            .with_family("destroy:compound", one_count_on(1))
            .with_operator("op:compound-a", one_count_on(0));

        let json = serde_json::to_string(&table).expect("table serializes");
        let restored: DirichletPriorTable = serde_json::from_str(&json).expect("table round-trips");

        assert_eq!(restored, table);
        assert_eq!(
            restored.for_action(&compound("op:compound-a", "repair-config:a")),
            &one_count_on(0),
            "the operator tier must survive the wire"
        );
        assert_eq!(
            restored.for_action(&compound("op:compound-b", "repair-config:b")),
            &one_count_on(1),
            "and so must the family tier it falls back to"
        );
    }

    /// The cap lives on [`DirichletClassPriors`]; these pin that routing a prior
    /// through either map cannot launder a value past it.
    #[test]
    fn deserializing_an_over_cap_prior_is_rejected_in_every_tier() {
        const OVER_CAP: &str = "[18446744073709551615,0,0,0,0,0,0,0,0]";
        for json in [
            format!(r#"{{"by_family":{{"destroy:x":{OVER_CAP}}}}}"#),
            format!(r#"{{"by_operator":{{"op:x":{OVER_CAP}}}}}"#),
            format!(r#"{{"default":{OVER_CAP}}}"#),
        ] {
            let parsed: Result<DirichletPriorTable, _> = serde_json::from_str(&json);
            assert!(
                parsed.is_err(),
                "an over-cap prior must be rejected, not clamped: {json}"
            );
        }
    }

    #[test]
    fn an_empty_table_serializes_to_an_empty_object() {
        let json = serde_json::to_string(&DirichletPriorTable::uniform()).expect("serializes");
        assert_eq!(
            json, "{}",
            "the default must add nothing to the config wire"
        );
    }
}
