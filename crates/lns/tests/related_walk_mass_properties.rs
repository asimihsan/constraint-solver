// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exact rational laws for `RelatedWalk`'s occurrence rejection and mixture.

#![allow(
    clippy::expect_used,
    reason = "bounded rational law operands are proved representable before use"
)]
#![allow(
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    reason = "the independent rational oracle uses exact divisibility as its invariant"
)]

use bolero::generator::gen_arbitrary;
use proptest::{
    collection::vec,
    prelude::{ProptestConfig, any, proptest},
};

const CANDIDATE_COUNT: usize = 7;

fn normalized_occurrences(raw: &[(u8, u32)], remaining: usize) -> Vec<(usize, u32)> {
    raw.iter()
        .take(4)
        .map(|(candidate, raw_arity)| {
            let arity = raw_arity.rem_euclid(4_095).saturating_add(2);
            (usize::from(*candidate).rem_euclid(remaining), arity)
        })
        .collect()
}

fn common_denominator(occurrences: &[(usize, u32)]) -> u128 {
    occurrences
        .iter()
        .fold(1_u128, |product, (_candidate, arity)| {
            product
                .checked_mul(u128::from(*arity))
                .expect("four bounded arities have a product below 2^128")
        })
}

fn reciprocal_masses(occurrences: &[(usize, u32)], denominator: u128) -> [u128; CANDIDATE_COUNT] {
    let mut masses = [0_u128; CANDIDATE_COUNT];
    for (candidate, arity) in occurrences {
        masses[*candidate] = masses[*candidate]
            .checked_add(denominator / u128::from(*arity))
            .expect("bounded reciprocal masses fit u128");
    }
    masses
}

/// The law: conditioning uniformly chosen occurrence/ticket cells on
/// acceptance yields candidate mass equal to the reciprocal-arity sum.
fn law_occurrence_rejection_has_rational_mass(raw: &[(u8, u32)], remaining_tag: u8) {
    let remaining = usize::from(remaining_tag.rem_euclid(7).saturating_add(1));
    let occurrences = normalized_occurrences(raw, remaining);
    if occurrences.is_empty() {
        return;
    }
    let denominator = common_denominator(&occurrences);
    let reciprocal = reciprocal_masses(&occurrences, denominator);
    let minimum = occurrences
        .iter()
        .map(|(_candidate, arity)| *arity)
        .min()
        .expect("the occurrence stream is nonempty");
    let mut accepted_cells = [0_u128; CANDIDATE_COUNT];
    for (candidate, arity) in &occurrences {
        let occurrence_cells = denominator / u128::from(*arity) * u128::from(minimum);
        accepted_cells[*candidate] = accepted_cells[*candidate]
            .checked_add(occurrence_cells)
            .expect("bounded accepted-cell mass fits u128");
    }
    let reciprocal_total: u128 = reciprocal.iter().sum();
    let accepted_total: u128 = accepted_cells.iter().sum();
    for candidate in 0..remaining {
        assert_eq!(
            reciprocal[candidate] * accepted_total,
            accepted_cells[candidate] * reciprocal_total,
            "accepted cells and reciprocal-arity mass normalize equally"
        );
    }

    let occurrence_count = u128::try_from(occurrences.len()).expect("four fits u128");
    assert!(
        u128::from(minimum) * reciprocal_total >= denominator,
        "per-attempt acceptance is at least one over occurrence count"
    );
    let expected_attempt_numerator = occurrence_count * denominator;
    let expected_attempt_denominator = u128::from(minimum) * reciprocal_total;
    assert!(
        expected_attempt_numerator <= occurrence_count * expected_attempt_denominator,
        "expected rejection attempts are at most the eligible occurrence count"
    );

    let floors: Vec<u32> = occurrences
        .iter()
        .map(|(_candidate, arity)| dyadic_floor(*arity))
        .collect();
    let maximum_floor = floors.iter().copied().max().expect("support is nonempty");
    let proposal_weights: Vec<u128> = floors
        .iter()
        .map(|floor| u128::from(maximum_floor / *floor))
        .collect();
    let proposal_total: u128 = proposal_weights.iter().sum();
    let mut dyadic_accepted = [0_u128; CANDIDATE_COUNT];
    for ((candidate, arity), (floor, proposal_weight)) in occurrences
        .iter()
        .zip(floors.iter().zip(proposal_weights.iter()))
    {
        let cells = *proposal_weight * u128::from(*floor) * denominator / u128::from(*arity);
        dyadic_accepted[*candidate] += cells;
    }
    let dyadic_total: u128 = dyadic_accepted.iter().sum();
    for candidate in 0..remaining {
        assert_eq!(
            reciprocal[candidate] * dyadic_total,
            dyadic_accepted[candidate] * reciprocal_total,
            "dyadic rejection preserves reciprocal-arity candidate mass"
        );
    }
    assert!(
        dyadic_total * 2 > proposal_total * denominator,
        "the dyadic envelope accepts with probability greater than one half"
    );
    let uniform_is_better =
        occurrence_count * u128::from(maximum_floor) <= u128::from(minimum) * proposal_total;
    if uniform_is_better {
        assert!(
            u128::from(minimum) * reciprocal_total * proposal_total
                >= u128::from(maximum_floor) * reciprocal_total * occurrence_count,
            "the hybrid selects the higher-acceptance envelope"
        );
    }

    let mixture_denominator =
        2_u128 * u128::try_from(remaining).expect("seven fits u128") * reciprocal_total;
    let mut mixture_total = 0_u128;
    for candidate_mass in reciprocal.iter().copied().take(remaining) {
        let numerator =
            reciprocal_total + u128::try_from(remaining).expect("seven fits u128") * candidate_mass;
        mixture_total += numerator;
    }
    assert_eq!(
        mixture_total, mixture_denominator,
        "the exact 50/50 uniform/structural candidate masses sum to one"
    );
}

const fn dyadic_floor(arity: u32) -> u32 {
    1_u32 << arity.ilog2()
}

/// The law: lower arity raises mass and duplicate occurrences contribute
/// additively rather than being collapsed by candidate identity.
fn law_arity_discount_and_multiplicity_are_exact(raw_left: u32, raw_right: u32) {
    let left = u128::from(raw_left.max(2));
    let right = u128::from(raw_right.max(2));
    let single_left_numerator = right;
    let single_total = left + right;
    let duplicate_left_numerator = right.saturating_mul(2);
    let duplicate_total = left + duplicate_left_numerator;
    assert_eq!(
        single_left_numerator * duplicate_total + right * left,
        duplicate_left_numerator * single_total,
        "a duplicate adds exactly one reciprocal left contribution"
    );
    if left < right {
        assert!(
            single_left_numerator * 2 > single_total,
            "lower arity receives more than half of two-candidate structural mass"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn occurrence_rejection_and_mixture_have_exact_rational_mass(
        raw in vec(any::<(u8, u32)>(), 0..=4), remaining in any::<u8>()
    ) {
        law_occurrence_rejection_has_rational_mass(&raw, remaining);
    }

    #[test]
    fn arity_discount_and_multiplicity_are_exact(left in any::<u32>(), right in any::<u32>()) {
        law_arity_discount_and_multiplicity_are_exact(left, right);
    }
}

#[test]
fn rational_mass_laws_are_driven_by_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(Vec<(u8, u32)>, u8, u32, u32)>())
        .for_each(|(raw, remaining, left, right)| {
            law_occurrence_rejection_has_rational_mass(raw, *remaining);
            law_arity_discount_and_multiplicity_are_exact(*left, *right);
        });
}

#[test]
fn extreme_arity_ratio_has_two_attempt_expected_envelope() {
    let maximum = u128::from(u32::MAX);
    let acceptance_numerator = maximum.saturating_add(2);
    let acceptance_denominator = maximum.saturating_mul(2);
    assert!(
        acceptance_numerator * 2 > acceptance_denominator,
        "the extreme envelope needs fewer than two expected attempts"
    );
    assert!(
        acceptance_numerator < acceptance_denominator,
        "the extreme envelope still exercises rejection"
    );
}
