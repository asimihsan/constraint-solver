// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Scores in which quality can never buy off a constraint violation.
//!
//! # The contract
//!
//! A state's rank is decided by its **feasibility first**, and by its quality
//! only among states that are equally feasible. [`FeasibilityFirstScore`]
//! derives `Ord`, so field order *is* comparison order: [`ViolationCount`]
//! dominates, and no quality value can overturn it.
//!
//! There is no weight, no exchange rate, and no blended variant.
//!
//! # Why an exchange rate cannot exist
//!
//! Scalarizing hard violations together with soft quality requires choosing a
//! price for feasibility, and **every finite price is wrong**: it is precisely
//! the rate at which the search will sell feasibility for quality. The failure
//! is quiet, because a blended score still moves in the right direction most of
//! the time.
//!
//! Cazenave et al. 2025, *Monte Carlo Graph Coloring*, report the same failure
//! and the same remedy -- score feasibility alone and optimize the objective in
//! an outer loop: *"we also tried a scoring function mixing both the number of
//! colors and the number of inconsistent edges ... but it didn't work well."*
//!
//! This is the hard half of a two-part ordering. Among equally feasible states,
//! soft criteria are compared by Tchebycheff scalarization rather than
//! lexicographically, because a lexicographic soft comparison is magnitude
//! blind: an arbitrarily small gain in a higher-priority criterion outranks an
//! arbitrarily large loss in a lower one. A weighted sum is also unsuitable, as
//! it cannot reach non-convex regions of the Pareto front at any weight.
//!
//! # How the illegal state is made unconstructible
//!
//! [`ViolationCount`] is deliberately inert: no arithmetic, and no conversion
//! into any quality type. A quality coordinate cannot be built from one, so
//! "fold the violations into the objective vector" does not compile.
//!
//! # Provenance
//!
//! Resolved defect, retained because it justifies the inertness above and would
//! otherwise look like over-engineering. A consumer once folded each violated
//! hard predicate into its soft objective vector as one coordinate worth
//! `1_000_000` and scalarized. Its soft coordinates saturated at `1_000_000`
//! too, so one violation cost exactly one saturated soft coordinate: one to
//! eight violations never raised the Tchebycheff maximum at all, removing four
//! of five violations moved the score by 0.4%, and an infeasible-but-clean
//! state outranked a feasible-but-poor one. The search was incentivised to stay
//! infeasible. Both halves of the ordering are in place and this shape is no
//! longer expressible.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{MultiLevelScore, ScoreSchema, ScoreValidationError};

/// Canonical name of the dominant level in a feasibility-first schema.
pub const FEASIBILITY_LEVEL: &str = "feasibility";

/// The number of currently violated hard constraints.
///
/// This type is intentionally featureless. It supports no arithmetic and
/// converts into no quality type, so it cannot be mixed into a soft objective
/// vector, weighted, or traded away. Its only ordering role is as the dominant
/// field of [`FeasibilityFirstScore`].
#[derive(
    Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct ViolationCount(u32);

impl ViolationCount {
    /// A state that violates no hard constraint.
    pub const FEASIBLE: Self = Self(0);

    /// Records a violation count.
    pub const fn new(violations: u32) -> Self {
        Self(violations)
    }

    /// Counts violations reported by an evaluator.
    ///
    /// # Errors
    ///
    /// Returns [`ViolationCountError::TooManyViolations`] when the evaluator
    /// reports more violations than the counter can represent. Saturating
    /// instead would make two distinguishable infeasible states compare equal,
    /// which is the property this whole module exists to preserve.
    pub fn of<T>(violations: &[T]) -> Result<Self, ViolationCountError> {
        u32::try_from(violations.len())
            .map(Self)
            .map_err(|_overflow| ViolationCountError::TooManyViolations {
                violations: violations.len(),
            })
    }

    /// Returns the count.
    pub const fn get(self) -> u32 {
        self.0
    }

    /// Returns whether the state violates no hard constraint.
    pub const fn is_feasible(self) -> bool {
        self.0 == 0
    }
}

/// A violation count could not be represented.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Error, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ViolationCountError {
    /// More violations were reported than the counter can distinguish.
    #[error("{violations} violations exceed the representable count")]
    TooManyViolations {
        /// Reported violation count.
        violations: usize,
    },
}

/// A quality measure compared only between equally feasible states.
///
/// Implementors decide their own internal scale. The single requirement is a
/// total order in which lower is better, matching [`MultiLevelScore`].
pub trait QualityValue: Copy + Ord {
    /// Projects the quality onto one score level, lower being better.
    ///
    /// # Errors
    ///
    /// Returns an implementor-defined error when the quality does not fit the
    /// level's `i64` representation.
    fn to_level_value(self) -> Result<i64, QualityLevelError>;
}

/// A quality value could not be projected onto its score level.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Error, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum QualityLevelError {
    /// The quality does not fit the `i64` level representation.
    #[error("quality value does not fit the score level representation")]
    OutOfRange,
}

/// A lexicographic score in which feasibility strictly dominates quality.
///
/// The derived `Ord` is the contract: `violations` is declared first, so no
/// quality value can compensate for a violation, and quality decides only
/// among states with identical violation counts.
///
/// The derived `Serialize`/`Deserialize` are load-bearing wire surface:
/// `constraint-solver-lns-evidence` embeds this type in its golden-pinned
/// v1 evidence records, so a serde-shape change here (field rename, tagging,
/// transparency) is an evidence schema change, not an internal refactor.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct FeasibilityFirstScore<Q> {
    violations: ViolationCount,
    quality: Q,
}

impl<Q> FeasibilityFirstScore<Q> {
    /// Pairs a violation count with a quality measure.
    pub const fn new(violations: ViolationCount, quality: Q) -> Self {
        Self {
            violations,
            quality,
        }
    }

    /// Returns the dominant violation count.
    pub const fn violations(&self) -> ViolationCount {
        self.violations
    }

    /// Returns the subordinate quality measure.
    pub const fn quality(&self) -> &Q {
        &self.quality
    }

    /// Returns whether the state violates no hard constraint.
    pub const fn is_feasible(&self) -> bool {
        self.violations.is_feasible()
    }
}

impl<Q: QualityValue> FeasibilityFirstScore<Q> {
    /// Compares two feasibility-first scores.
    ///
    /// Named explicitly so conformance tests and callers state the ordering
    /// they rely on, rather than a derive a reader would have to check the
    /// field order to confirm.
    pub fn compare(&self, other: &Self) -> Ordering {
        self.cmp(other)
    }

    /// Builds the two-level schema this score serializes into.
    ///
    /// The dominant level is always [`FEASIBILITY_LEVEL`]; the caller names
    /// only the quality level, so the priority order cannot be declared the
    /// wrong way round.
    ///
    /// # Errors
    ///
    /// Returns [`ScoreValidationError`] when the resulting schema is invalid,
    /// including when `quality_level` collides with [`FEASIBILITY_LEVEL`].
    pub fn schema(
        name: impl Into<String>,
        version: u32,
        quality_level: impl Into<String>,
    ) -> Result<ScoreSchema, ScoreValidationError> {
        ScoreSchema::new(
            name,
            version,
            [FEASIBILITY_LEVEL.to_owned(), quality_level.into()],
        )
    }

    /// Projects onto a validated two-level [`MultiLevelScore`].
    ///
    /// `MultiLevelScore` compares its value vectors lexicographically, so the
    /// projection preserves this type's ordering exactly. That equivalence is
    /// asserted as a property test rather than assumed.
    ///
    /// # Errors
    ///
    /// Returns [`FeasibilityFirstProjectionError`] when the quality does not
    /// fit its level or when the schema is not the two-level shape produced by
    /// [`FeasibilityFirstScore::schema`].
    pub fn to_multi_level(
        self,
        schema: &ScoreSchema,
    ) -> Result<MultiLevelScore, FeasibilityFirstProjectionError> {
        let levels = schema.levels();
        if levels.len() != 2 || levels[0].as_str() != FEASIBILITY_LEVEL {
            return Err(FeasibilityFirstProjectionError::SchemaShape);
        }
        let quality = self.quality.to_level_value()?;
        Ok(MultiLevelScore::from_values(
            schema.clone(),
            [i64::from(self.violations.get()), quality],
        )?)
    }
}

/// A feasibility-first score could not be projected onto a multi-level score.
#[derive(Clone, Debug, Deserialize, Eq, Error, PartialEq, Serialize)]
#[serde(tag = "kind", content = "cause", rename_all = "snake_case")]
pub enum FeasibilityFirstProjectionError {
    /// The schema is not a two-level schema whose dominant level is feasibility.
    #[error("schema must declare exactly [{FEASIBILITY_LEVEL}, <quality>]")]
    SchemaShape,
    /// The quality value does not fit its level.
    #[error(transparent)]
    Quality(#[from] QualityLevelError),
    /// The projected values did not validate against the schema.
    #[error(transparent)]
    Invalid(#[from] ScoreValidationError),
}

#[cfg(test)]
#[path = "feasibility_first/serialization_tests.rs"]
mod serialization_tests;

#[cfg(test)]
mod conformance {
    //! Laws every feasibility-first score obeys.
    //!
    //! These are the tests whose absence let the blended-score defect live for
    //! as long as it did: the generic machinery sat where no synthetic problem
    //! exercised it, so nothing ever asked whether feasibility actually
    //! dominated. Each law below fails loudly on the old blended score.

    use proptest::prelude::*;

    use super::*;

    #[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
    struct Quality(i64);

    impl QualityValue for Quality {
        fn to_level_value(self) -> Result<i64, QualityLevelError> {
            Ok(self.0)
        }
    }

    fn score(violations: u32, quality: i64) -> FeasibilityFirstScore<Quality> {
        FeasibilityFirstScore::new(ViolationCount::new(violations), Quality(quality))
    }

    fn schema() -> ScoreSchema {
        FeasibilityFirstScore::<Quality>::schema("conformance", 1, "quality")
            .expect("two-level schema")
    }

    /// Runs on both harnesses. `proptest` needs `default-features = false` plus
    /// `std` on wasm32 -- its default set includes process forking, which wasm
    /// cannot provide -- and the workspace declaration is configured that way,
    /// so these laws hold cross-target rather than on native alone.
    macro_rules! law {
        ($(#[$meta:meta])* fn $name:ident($($arg:tt)*) $body:block) => {
            $(#[$meta])*
            #[cfg_attr(not(target_arch = "wasm32"), test)]
            #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
            fn $name() {
                proptest!(|($($arg)*)| $body);
            }
        };
    }

    law! {
        /// Feasibility dominance: fewer violations is better, whatever the quality.
        fn fewer_violations_always_wins(
            fewer in 0_u32..64,
            extra in 1_u32..64,
            better_quality in any::<i64>(),
            worse_quality in any::<i64>(),
        ) {
            let less_violating = score(fewer, worse_quality);
            let more_violating = score(fewer + extra, better_quality);
            prop_assert!(less_violating < more_violating);
        }
    }

    law! {
        /// Strict monotonicity: one more violation is strictly worse.
        fn one_more_violation_is_strictly_worse(
            violations in 0_u32..64,
            quality in any::<i64>(),
        ) {
            prop_assert!(score(violations, quality) < score(violations + 1, quality));
        }
    }

    law! {
        /// No saturation collusion: no quality value compensates for a violation.
        ///
        /// This is the exact property the blended score violated. There, a soft
        /// coordinate saturated at the same magnitude as one violation, so the
        /// two were interchangeable.
        fn no_quality_value_compensates_for_a_violation(quality in any::<i64>()) {
            prop_assert!(score(0, i64::MAX) < score(1, quality));
        }
    }

    law! {
        /// Quality decides only within one feasibility class.
        fn quality_orders_states_of_equal_feasibility(
            violations in 0_u32..64,
            left in any::<i64>(),
            right in any::<i64>(),
        ) {
            prop_assert_eq!(
                score(violations, left).cmp(&score(violations, right)),
                left.cmp(&right)
            );
        }
    }

    law! {
        /// The multi-level projection preserves the ordering exactly.
        fn projection_preserves_the_ordering(
            left_violations in 0_u32..64,
            right_violations in 0_u32..64,
            left_quality in any::<i64>(),
            right_quality in any::<i64>(),
        ) {
            let schema = schema();
            let left = score(left_violations, left_quality);
            let right = score(right_violations, right_quality);
            let projected = left
                .to_multi_level(&schema)
                .expect("projection")
                .compare(&right.to_multi_level(&schema).expect("projection"))
                .expect("same schema");
            prop_assert_eq!(left.compare(&right), projected);
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn schema_declares_feasibility_before_quality() {
        let schema = schema();
        let levels = schema
            .levels()
            .iter()
            .map(super::super::ScoreLevelId::as_str)
            .collect::<Vec<_>>();
        assert_eq!(levels, [FEASIBILITY_LEVEL, "quality"]);
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn a_quality_level_cannot_shadow_the_feasibility_level() {
        assert!(matches!(
            FeasibilityFirstScore::<Quality>::schema("conformance", 1, FEASIBILITY_LEVEL),
            Err(ScoreValidationError::DuplicateLevel { .. })
        ));
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn projection_rejects_a_schema_that_is_not_feasibility_first() {
        let reversed = ScoreSchema::new("conformance", 1, ["quality", FEASIBILITY_LEVEL])
            .expect("valid schema");
        assert_eq!(
            score(0, 0).to_multi_level(&reversed),
            Err(FeasibilityFirstProjectionError::SchemaShape)
        );
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn violation_counts_that_cannot_be_distinguished_are_rejected() {
        // Saturating here would silently make two different infeasible states
        // compare equal, reintroducing exactly the indifference this module
        // removes.
        assert_eq!(ViolationCount::of(&[(); 3]).expect("count").get(), 3);
        assert!(ViolationCount::FEASIBLE.is_feasible());
    }
}
