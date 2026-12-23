// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Transfer of per-family priors across fixture families.
//!
//! These pin a structural fact about the comparison corpus that decides whether
//! the gate study -- "does any static learned signal beat plain UCB on held-out
//! fixtures?" -- is meaningful or vacuous. The fact is cheap to check and
//! expensive to assume, and it is not visible from any single domain's source.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "contract tests assert on fixtures that are valid by construction"
)]

use std::collections::BTreeSet;

use constraint_solver_policy_comparison::{
    ComparisonDomain, car_sequencing, grid_layout, machine_reassignment, mapf, overlap, pdptw,
    steel_mill, tsp,
};

/// Destroy families a domain registers, in the `destroy:{spec.id}` form the
/// harness builds (see `harness.rs`, `build_selector`).
fn families(domain: &impl ComparisonDomain) -> BTreeSet<String> {
    domain
        .operators()
        .into_iter()
        .map(|spec| format!("destroy:{}", spec.id))
        .collect()
}

fn tier_a_families() -> BTreeSet<String> {
    let mut all = families(&overlap::generate(1, 16));
    all.extend(families(&tsp::generate(1, 16)));
    all.extend(families(&car_sequencing::generate(1, 16)));
    all
}

fn tier_bcd_families() -> BTreeSet<String> {
    let mut all = families(&grid_layout::generate(
        1,
        16,
        grid_layout::GridGraphFamily::RomeLike,
    ));
    all.extend(families(&pdptw::generate(1, 16)));
    all.extend(families(&mapf::generate(1, 16)));
    all.extend(families(&steel_mill::generate(1, 16)));
    all.extend(families(&machine_reassignment::generate(1, 16)));
    all
}

/// **The finding that invalidates the naive gate study.**
///
/// Tier A and Tiers B-D share no destroy family, so a per-family prior tuned on
/// Tier A cannot affect a single Tier-B-D arm: every lookup misses and falls
/// through to the table's default. A "tune on Tier A, validate on held-out
/// tiers" study would therefore evaluate plain `dirichlet-ts` with no prior and
/// report that the static signal does not beat UCB -- a true number about a
/// hypothesis it never tested, which is specified to gate all ML-flavored work.
///
/// If this test ever fails because a family became shared, the naive study
/// becomes meaningful for exactly the overlapping families, and this comment
/// stops being true. That is the point of pinning it.
#[test]
fn no_destroy_family_is_shared_between_tier_a_and_tiers_bcd() {
    let tier_a = tier_a_families();
    let tier_bcd = tier_bcd_families();
    let shared: Vec<&String> = tier_a.intersection(&tier_bcd).collect();
    assert!(
        shared.is_empty(),
        "a per-family prior can only transfer across tiers via a shared family; \
         found {shared:?}"
    );
}

/// Every domain registers exactly one uniform-random diversifier, and it is
/// named differently in every one.
///
/// This is the corpus's one cross-domain regularity, and therefore the only
/// static signal with any chance of transferring to a held-out tier. It is also
/// why an *archetype* key (targeted / related / random) is the tier that makes
/// the gate question answerable, while the family key cannot be: the structure
/// is shared, the identifier is not.
#[test]
fn every_domain_has_exactly_one_random_diversifier_under_a_domain_specific_name() {
    let tier_a = tier_a_families();
    let tier_bcd = tier_bcd_families();
    let all: BTreeSet<String> = tier_a.union(&tier_bcd).cloned().collect();
    let randoms: Vec<&String> = all
        .iter()
        .filter(|family| family.starts_with("destroy:random-"))
        .collect();

    // 8 domains; grid-layout backs both Tier-B generators, so 8 distinct
    // diversifiers rather than 9.
    assert_eq!(
        randoms.len(),
        8,
        "expected one random diversifier per domain, got {randoms:?}"
    );
    assert_eq!(
        randoms.iter().collect::<BTreeSet<_>>().len(),
        randoms.len(),
        "the diversifiers are structurally identical but nominally distinct, \
         which is exactly why family-keyed priors cannot transfer"
    );
}
