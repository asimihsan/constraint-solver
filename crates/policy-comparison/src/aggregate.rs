// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Turning raw runs into the report's per-fixture and macro summaries.
//!
//! Normalization is per fixture-seed cell: each policy's scalar is divided by
//! the best scalar in its own cell, so **lower is better** and the cell winner
//! scores exactly [`PER_MILLE`]. Both aggregation steps then combine those
//! ratios geometrically rather than arithmetically -- see [`crate::geomean`]
//! for why the choice of average decides whether an unrelated policy joining
//! the protocol can reorder the rest.

#![allow(
    clippy::redundant_pub_crate,
    reason = "This private module's items are crate-internal report plumbing, \
              not re-exported; `pub(crate)` states that intent and `pub` would \
              instead trip `unreachable_pub`."
)]

use crate::PER_MILLE;
use crate::engine::{ComparisonRunRecord, FixturePolicySummary, PolicyMacroSummary};
use crate::geomean::geometric_mean_per_mille;
use crate::outcomes::fixture_outcomes;
use crate::protocol::ComparisonProtocol;

/// Largest ratio the fixed-point kernel can accept.
///
/// `Fx::from_small_int` takes an `i64`, so a ratio past `i64::MAX` cannot be
/// logged at all and [`geometric_mean_per_mille`] would return `None` -- which
/// the callers below turn into *parity*, reporting a catastrophic policy as
/// tied with the best. Saturating here keeps the answer merely wrong-in-the-
/// extreme instead of inverted.
///
/// This is a **representation bound, not a policy**, and the distinction is the
/// whole lesson of this module: the 10x cap that used to live here was
/// trivially reachable and silently reordered policies. This one needs a
/// candidate ~9.2e15 times its cell baseline, and two policies must *both*
/// exceed it before they flatten together -- at which point the report is
/// meaningless regardless. It is not claimed to be unreachable; it is claimed
/// to be past the point where the numbers mean anything.
///
/// `u64::MAX >> 1` is exactly `i64::MAX` (both are `2^63 - 1`) and needs no
/// cast, which the crate's lints forbid.
const RATIO_DOMAIN_MAX: u64 = u64::MAX >> 1_u32;

/// `value` as a per-mille ratio of `best`, offset so a zero baseline is an
/// ordinary case rather than a special one.
///
/// Computes `(value + 1) / (best + 1)`, not `value / best`. Scores are costs
/// that legitimately reach zero, and dividing by a zero baseline has no answer;
/// the previous code branched to a constant there, which flattened *every*
/// positive candidate to one value and so reordered policies exactly the way
/// the removed 10x cap did -- a cell where the best policy scores 0 made 1 and
/// 100 indistinguishable.
///
/// The offset is applied uniformly, which is what keeps
/// [`geomean`](crate::geomean)'s invariance intact rather than trading one
/// flattening for another: the `best + 1` denominator is common to every policy
/// in the cell, so it cancels out of any comparison between them --
/// `(a+1)/(r+1) / [(b+1)/(r+1)] = (a+1)/(b+1)`, with no `r` left. Parity still
/// lands exactly on [`PER_MILLE`] when a policy equals the cell best, and no
/// ratio can fall below it, which `geomean`'s `ln` domain depends on.
///
/// The arithmetic is `u128` so that nothing saturates *before* the division.
/// Doing the multiply in `u64` looks safe and is not: `(value + 1) * 1000`
/// saturates once the candidate passes ~1.8e16, and a saturated numerator over
/// a large baseline collapses toward 1 -- `normalized_per_mille(i64::MAX,
/// i64::MAX)` returned **1** where parity is 1000, so a policy *tied* with the
/// best read as a thousandfold win and fell below the floor this doc claims.
/// In `u128` the widest product is `(2^63) * 1000`, about 8.5e21 against
/// `u128::MAX` (3.4e38), so the quotient is exact and clamping happens only
/// afterwards, on the result.
///
/// Both arguments are floored at zero: a negative cost has no meaningful ratio.
fn normalized_per_mille(value: i64, best: i64) -> u64 {
    let candidate = u128::from(u64::try_from(value.max(0)).unwrap_or(0)) + 1;
    // Never zero, so the division below cannot fault.
    let baseline = u128::from(u64::try_from(best.max(0)).unwrap_or(0)) + 1;
    let ratio = candidate
        .checked_mul(u128::from(PER_MILLE))
        .and_then(|scaled| scaled.checked_div(baseline))
        .unwrap_or_else(|| u128::from(PER_MILLE));
    u64::try_from(ratio.min(u128::from(RATIO_DOMAIN_MAX))).unwrap_or(RATIO_DOMAIN_MAX)
}

fn mean_u64(total: u64, count: u64) -> u64 {
    total.checked_div(count).unwrap_or(0)
}

fn mean_i64(total: i64, count: i64) -> i64 {
    total.checked_div(count).unwrap_or(0)
}

fn cell_best(runs: &[ComparisonRunRecord], fixture_id: &str, seed: u64) -> i64 {
    runs.iter()
        .filter(|run| run.fixture_id == fixture_id && run.seed == seed)
        .map(|run| run.best_scalar)
        .min()
        .unwrap_or(0)
}

pub(crate) fn fixture_policy_summaries(
    protocol: &ComparisonProtocol,
    runs: &[ComparisonRunRecord],
) -> Vec<FixturePolicySummary> {
    let mut summaries = Vec::new();
    for fixture in &protocol.fixtures {
        for policy in &protocol.policies {
            let cell_runs: Vec<&ComparisonRunRecord> = runs
                .iter()
                .filter(|run| run.fixture_id == fixture.id && &run.policy == policy)
                .collect();
            if cell_runs.is_empty() {
                continue;
            }
            let count = u64::try_from(cell_runs.len()).unwrap_or(1);
            let scalar_total = cell_runs
                .iter()
                .fold(0_i64, |total, run| total.saturating_add(run.best_scalar));
            let normalized: Vec<u64> = cell_runs
                .iter()
                .map(|run| {
                    normalized_per_mille(run.best_scalar, cell_best(runs, &fixture.id, run.seed))
                })
                .collect();
            let runtime_total = cell_runs
                .iter()
                .fold(0_u64, |total, run| total.saturating_add(run.runtime_micros));
            summaries.push(FixturePolicySummary {
                fixture_id: fixture.id.clone(),
                policy: policy.clone(),
                mean_best_scalar: mean_i64(scalar_total, i64::try_from(count).unwrap_or(1)),
                // `None` needs an empty cell or a non-positive ratio. Neither can
                // happen: the cell is non-empty by the guard above, and
                // `normalized_per_mille` is bounded below by `PER_MILLE` because
                // it divides by the cell minimum. Parity is the right degenerate
                // value anyway -- it is what a cell of all-equal ratios yields.
                geomean_normalized_per_mille: geometric_mean_per_mille(&normalized)
                    .unwrap_or(PER_MILLE),
                mean_runtime_micros: mean_u64(runtime_total, count),
                runs: count,
            });
        }
    }
    summaries
}

pub(crate) fn macro_summaries(
    protocol: &ComparisonProtocol,
    per_fixture: &[FixturePolicySummary],
) -> Vec<PolicyMacroSummary> {
    protocol
        .policies
        .iter()
        .map(|policy| {
            let rows: Vec<&FixturePolicySummary> = per_fixture
                .iter()
                .filter(|summary| &summary.policy == policy)
                .collect();
            let count = u64::try_from(rows.len()).unwrap_or(1).max(1);
            let normalized: Vec<u64> = rows
                .iter()
                .map(|row| row.geomean_normalized_per_mille)
                .collect();
            let runtime_total = rows.iter().fold(0_u64, |total, row| {
                total.saturating_add(row.mean_runtime_micros)
            });
            let outcomes = fixture_outcomes(protocol, per_fixture, policy);
            PolicyMacroSummary {
                policy: policy.clone(),
                // Parity on `None` (no fixtures ran for this policy): the same
                // degenerate value an all-equal field would produce.
                geomean_normalized_per_mille: geometric_mean_per_mille(&normalized)
                    .unwrap_or(PER_MILLE),
                mean_runtime_micros: mean_u64(runtime_total, count),
                fixtures_won: outcomes.won,
                fixtures_tied: outcomes.tied,
                fixtures_lost: outcomes.lost,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{ComparisonFixture, PROTOCOL_SCHEMA, PROTOCOL_VERSION};

    fn fixture(id: &str) -> ComparisonFixture {
        ComparisonFixture {
            id: id.to_owned(),
            generator: "grid-layout".to_owned(),
            instance_seed: 1,
            size: 8,
            iterations: 100,
            attachment_per_mille: None,
        }
    }

    fn protocol(policies: &[&str], fixture_ids: &[&str]) -> ComparisonProtocol {
        ComparisonProtocol {
            protocol_schema: PROTOCOL_SCHEMA.to_owned(),
            protocol_version: PROTOCOL_VERSION,
            policies: policies.iter().map(|label| (*label).to_owned()).collect(),
            seeds: vec![1],
            context_manifests: Vec::new(),
            runtime_regression_per_mille: 1200,
            fixtures: fixture_ids.iter().map(|id| fixture(id)).collect(),
        }
    }

    fn record(fixture_id: &str, policy: &str, best_scalar: i64) -> ComparisonRunRecord {
        ComparisonRunRecord {
            fixture_id: fixture_id.to_owned(),
            policy: policy.to_owned(),
            seed: 1,
            seed_scalar: 10_000,
            best_scalar,
            best_violations: 0,
            best_objective: best_scalar,
            accepted_count: 1,
            rejected_count: 0,
            iterations_run: 100,
            runtime_micros: 1000,
        }
    }

    /// The claim the whole change rests on, exercised where it actually lives:
    /// through both aggregation stages composed, not on hand-built arrays.
    ///
    /// `a` and `b` keep their raw scores throughout. Admitting `c` -- which wins
    /// `f1` outright and so seizes the cell reference `a` and `b` were
    /// normalized against -- must not reorder `a` against `b`.
    ///
    /// The fixture is chosen so **`b` strictly beats `a`**, both before and
    /// after, rather than tying: a tie would let this pass for an
    /// implementation that returned a constant, which is precisely the defect
    /// `geomean`'s own ranking test shipped with earlier in this diff. Concrete
    /// numbers, lower-is-better:
    ///
    /// | | without `c` | with `c`, uncapped | with `c`, capped at 10x |
    /// |---|---|---|---|
    /// | `a` | 2828 | 6325 | 3162 |
    /// | `b` | **2236** | **5000** | 5000 |
    /// | winner | `b` | `b` | `a` -- **wrong** |
    ///
    /// `c` drops `f1`'s baseline to 10, which sends `a`'s true ratio there to
    /// `40_000`. A 10x ceiling would clamp that to `10_000` and hand `a` a win it
    /// did not earn. That is the whole reason ranking stays uncapped; see
    /// [`ZERO_BASELINE_RATIO`].
    #[test]
    fn admitting_a_new_policy_does_not_reorder_existing_policies() {
        let runs = |with_c: bool| {
            let mut runs = vec![
                record("f0", "a", 10),
                record("f0", "b", 50),
                record("f1", "a", 400),
                record("f1", "b", 50),
            ];
            if with_c {
                runs.push(record("f0", "c", 10));
                runs.push(record("f1", "c", 10));
            }
            runs
        };
        let rank = |with_c: bool| {
            let policies: &[&str] = if with_c {
                &["a", "b", "c"]
            } else {
                &["a", "b"]
            };
            let proto = protocol(policies, &["f0", "f1"]);
            let per_fixture = fixture_policy_summaries(&proto, &runs(with_c));
            let macros = macro_summaries(&proto, &per_fixture);
            let of = |policy: &str| -> u64 {
                macros
                    .iter()
                    .find(|summary| summary.policy == policy)
                    .expect("policy is in the protocol")
                    .geomean_normalized_per_mille
            };
            (of("a"), of("b"))
        };

        let (a_alone, b_alone) = rank(false);
        let (a_with_c, b_with_c) = rank(true);

        // Assert the order itself at both ends, not the agreement of two
        // booleans: a constant-returning implementation ties, and a tie would
        // satisfy any equality-of-comparisons check.
        assert!(
            b_alone < a_alone,
            "b should beat a before c is admitted: b={b_alone}, a={a_alone}"
        );
        assert!(
            b_with_c < a_with_c,
            "admitting policy c reordered the existing policies: b={b_with_c}, \
             a={a_with_c} (b won by {b_alone} vs {a_alone} without c, and \
             nothing about a or b changed)"
        );
    }

    /// The re-review's P1, end to end: same shape as
    /// `admitting_a_new_policy_does_not_reorder_existing_policies`, but the
    /// newcomer scores **zero** on the fixture it wins. That used to send the
    /// cell down the zero-baseline branch, where every existing policy with a positive score
    /// collapsed onto one constant and `a` handed its win to `b`.
    ///
    /// Zero is a reachable score -- the scalar is `violations * 10^6 +
    /// objective`, and a policy that solves a fixture cleanly scores exactly 0
    /// -- so this is an ordinary case, not a corner.
    #[test]
    fn a_zero_scoring_newcomer_does_not_reorder_existing_policies() {
        let runs = |with_c: bool| {
            let mut runs = vec![
                record("f0", "a", 1),
                record("f0", "b", 100),
                record("f1", "a", 100),
                record("f1", "b", 2),
            ];
            if with_c {
                runs.push(record("f0", "c", 0));
                runs.push(record("f1", "c", 2));
            }
            runs
        };
        let rank = |with_c: bool| {
            let policies: &[&str] = if with_c {
                &["a", "b", "c"]
            } else {
                &["a", "b"]
            };
            let proto = protocol(policies, &["f0", "f1"]);
            let macros = macro_summaries(&proto, &fixture_policy_summaries(&proto, &runs(with_c)));
            let of = |policy: &str| -> u64 {
                macros
                    .iter()
                    .find(|summary| summary.policy == policy)
                    .expect("policy is in the protocol")
                    .geomean_normalized_per_mille
            };
            (of("a"), of("b"))
        };

        let (a_alone, b_alone) = rank(false);
        let (a_with_c, b_with_c) = rank(true);

        assert!(
            a_alone < b_alone,
            "a should beat b before c is admitted: a={a_alone}, b={b_alone}"
        );
        assert!(
            a_with_c < b_with_c,
            "a zero-scoring newcomer reordered the existing policies: a={a_with_c}, \
             b={b_with_c} (a won by {a_alone} vs {b_alone} without c)"
        );
    }

    /// Guards the one reachable `.unwrap_or(PER_MILLE)`: a policy the protocol
    /// declares but that produced no runs has no rows to summarize. It reports
    /// parity rather than 0 -- both are degenerate, but 0 in a lower-is-better
    /// report reads as an outright win over every policy that did run.
    #[test]
    fn a_policy_with_no_runs_reports_parity_not_a_spurious_win() {
        let proto = protocol(&["a", "ghost"], &["f0"]);
        let macros = macro_summaries(
            &proto,
            &fixture_policy_summaries(&proto, &[record("f0", "a", 100)]),
        );
        let ghost = macros
            .iter()
            .find(|summary| summary.policy == "ghost")
            .expect("declared in the protocol");

        assert_eq!(ghost.geomean_normalized_per_mille, PER_MILLE);
        assert_eq!(
            ghost.fixtures_won, 0,
            "a policy that ran nothing won nothing"
        );
    }

    /// Pins the direction the entire report reads by: the cell best scores
    /// exactly parity and worse policies score above it, so **lower is
    /// better**. Inverting this silently reports the worst policy as the
    /// winner -- see [`crate::outcomes`], which depends on the same ordering.
    #[test]
    fn normalization_is_parity_at_best_and_handles_a_zero_baseline() {
        assert_eq!(normalized_per_mille(500, 500), PER_MILLE);
        assert_eq!(normalized_per_mille(0, 0), PER_MILLE);
        // (750+1)/(500+1) rather than 750/500: the offset is uniform, so it
        // shifts the number slightly (1499, not 1500) and leaves every
        // comparison alone.
        assert_eq!(normalized_per_mille(750, 500), 1499);
        // A zero baseline is an ordinary division now, not a branch to a
        // constant, so distinct candidates stay distinct.
        assert_eq!(normalized_per_mille(1, 0), 2000);
        assert_eq!(normalized_per_mille(100, 0), 101_000);
    }

    /// The regression for the re-review's P1. A zero baseline used to send
    /// every positive candidate to one constant, which is the same flattening
    /// the 10x cap performed and reorders policies the same way: with best = 0,
    /// a candidate of 1 and a candidate of 100 both became `10_000`.
    #[test]
    fn a_zero_baseline_keeps_candidates_distinct() {
        let near = normalized_per_mille(1, 0);
        let far = normalized_per_mille(100, 0);
        assert!(
            near < far,
            "a zero baseline flattened 1 and 100 to the same ratio: {near} vs {far}"
        );
    }

    /// Parity is parity at every magnitude. Doing `(value + 1) * 1000` in
    /// `u64` saturates past ~1.8e16, and a saturated numerator over a large
    /// baseline collapses toward 1 -- this returned `1` for max-vs-max, a
    /// thousandfold *win* for a policy that merely tied, and below the parity
    /// floor `geomean`'s domain assumes. The zero-baseline domain test misses
    /// it because a baseline of 1 never exercises the division.
    #[test]
    fn parity_holds_at_every_magnitude() {
        for best in [0_i64, 1, 1_000, 10_i64.pow(15), 10_i64.pow(17), i64::MAX] {
            assert_eq!(
                normalized_per_mille(best, best),
                PER_MILLE,
                "a policy equal to the cell best must score parity, at best = {best}"
            );
        }
    }

    /// The ratio must stay truthful against a large baseline, not just a small
    /// one: 2x worse is ~2000 whether the scores are single digits or 1e16.
    #[test]
    fn a_large_nonzero_baseline_still_yields_a_true_ratio() {
        assert_eq!(normalized_per_mille(2, 1), 1500); // (2+1)/(1+1)
        let big = 10_i64.pow(16);
        let ratio = normalized_per_mille(2 * big, big);
        assert!(
            (1999..=2000).contains(&ratio),
            "2x worse at scale 1e16 should read ~2000, got {ratio}"
        );
    }

    /// A ratio past the old 10x ceiling must survive intact. Clamping here is
    /// what let an unrelated policy reorder the existing policies; see
    /// `admitting_a_new_policy_does_not_reorder_existing_policies`.
    #[test]
    fn a_large_ratio_is_reported_not_saturated() {
        assert_eq!(normalized_per_mille(39, 0), 40_000);
        assert_eq!(normalized_per_mille(999_999, 0), 1_000_000_000);
    }

    /// The representation bound is a real ceiling, unlike the removed policy
    /// cap: past `i64::MAX` the kernel cannot take the value at all, and the
    /// alternative is `None` becoming parity -- the worst policy reported as
    /// tied with the best.
    #[test]
    fn a_ratio_past_the_kernel_domain_saturates_rather_than_reporting_parity() {
        let absurd = normalized_per_mille(i64::MAX, 0);
        assert_eq!(absurd, RATIO_DOMAIN_MAX);
        assert_ne!(absurd, PER_MILLE, "must never read as tied-with-best");
        assert!(geometric_mean_per_mille(&[absurd]).is_some());
    }

    /// A ratio can never sit below parity: the baseline is the cell minimum,
    /// so the numerator is always at least the denominator. `geomean`'s `ln`
    /// domain relies on this staying true.
    #[test]
    fn normalization_never_falls_below_parity() {
        for best in 1_i64..=50 {
            for value in best..=200 {
                let ratio = normalized_per_mille(value, best);
                assert!(
                    ratio >= PER_MILLE,
                    "ratio {ratio} fell below parity for value {value}, best {best}"
                );
            }
        }
    }
}
