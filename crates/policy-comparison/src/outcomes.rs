// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Per-fixture win/tie/loss tallies for the comparison report.
//!
//! The macro average cannot show its own distribution: a policy that wins one
//! fixture by a wide margin and loses the rest narrowly can still lead the
//! mean. Valentin (2022) reported an aggregate gain of 8% for a
//! cluster-configured selector that lost on 62 of 100 instances. Pair the mean
//! with fixture counts to show how broadly a policy performs well.

#![allow(
    clippy::redundant_pub_crate,
    reason = "This private module's items are crate-internal report plumbing, \
              not re-exported; `pub(crate)` states that intent and `pub` would \
              instead trip `unreachable_pub`. The fields stay plain `pub` \
              because the struct is already crate-private, so their effective \
              visibility is identical and a scoped modifier would trip \
              `field_scoped_visibility_modifiers`."
)]

use serde::Serialize;

use crate::engine::FixturePolicySummary;
use crate::protocol::ComparisonProtocol;

/// How one policy fared against the field, counted in fixtures.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub(crate) struct FixtureOutcomes {
    /// Fixtures where this policy alone scored best.
    pub won: u64,
    /// Fixtures where this policy shared the best score.
    pub tied: u64,
    /// Fixtures where some other policy scored strictly better.
    pub lost: u64,
}

/// How close two summaries must be before this counts them as tied.
///
/// Not a fudge factor: [`crate::geomean`] documents that summaries are integers
/// and can differ by about one per mille purely from quantization, so a
/// one-unit gap carries no information about the policies. Classifying it as a
/// win would let rounding noise manufacture the very number the report's claim
/// rests on. Erring toward a tie understates a real difference by at most one
/// unit; erring toward a win invents one.
///
/// Applied to **both** the tie test and the loss test below, so a summary
/// cannot be simultaneously "not tied with best" and "not a loss".
const TIE_BAND_PER_MILLE: u64 = 1;

/// Counts the fixtures `policy` won, tied, and lost against the whole field.
///
/// Scores are the already-normalized per-fixture summaries, where **lower is
/// better**: `normalized_per_mille` divides by the *minimum* scalar in the
/// fixture-seed cell, so the best policy scores 1000 and worse ones score
/// above it. A fixture the policy never ran is absent from the tally rather
/// than counted as a loss. Comparisons carry [`TIE_BAND_PER_MILLE`] of
/// tolerance.
pub(crate) fn fixture_outcomes(
    protocol: &ComparisonProtocol,
    per_fixture: &[FixturePolicySummary],
    policy: &str,
) -> FixtureOutcomes {
    let mut outcomes = FixtureOutcomes::default();
    for fixture in &protocol.fixtures {
        let in_cell = |summary: &&FixturePolicySummary| summary.fixture_id == fixture.id;
        let Some(mine) = per_fixture
            .iter()
            .find(|summary| in_cell(summary) && summary.policy == policy)
        else {
            continue;
        };
        let Some(best) = per_fixture
            .iter()
            .filter(in_cell)
            .map(|summary| summary.geomean_normalized_per_mille)
            .min()
        else {
            continue;
        };
        // Saturating because `best` is a minimum over a set containing `mine`,
        // so anything below it is unrepresentable rather than merely unexpected.
        let ties_best = |value: u64| value.saturating_sub(best) <= TIE_BAND_PER_MILLE;
        let sharers = per_fixture
            .iter()
            .filter(|summary| in_cell(summary) && ties_best(summary.geomean_normalized_per_mille))
            .count();

        if ties_best(mine.geomean_normalized_per_mille) {
            if sharers > 1 {
                outcomes.tied = outcomes.tied.saturating_add(1);
            } else {
                outcomes.won = outcomes.won.saturating_add(1);
            }
        } else {
            outcomes.lost = outcomes.lost.saturating_add(1);
        }
    }
    outcomes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{ComparisonFixture, PROTOCOL_SCHEMA, PROTOCOL_VERSION};

    fn summary(fixture_id: &str, policy: &str, normalized: u64) -> FixturePolicySummary {
        FixturePolicySummary {
            fixture_id: fixture_id.to_owned(),
            policy: policy.to_owned(),
            mean_best_scalar: 0,
            geomean_normalized_per_mille: normalized,
            mean_runtime_micros: 0,
            runs: 1,
        }
    }

    fn protocol_over(fixture_ids: &[&str]) -> ComparisonProtocol {
        ComparisonProtocol {
            protocol_schema: PROTOCOL_SCHEMA.to_owned(),
            protocol_version: PROTOCOL_VERSION,
            policies: Vec::new(),
            seeds: Vec::new(),
            context_manifests: Vec::new(),
            runtime_regression_per_mille: 0,
            fixtures: fixture_ids
                .iter()
                .map(|id| ComparisonFixture {
                    id: (*id).to_owned(),
                    generator: String::new(),
                    instance_seed: 0,
                    size: 0,
                    iterations: 0,
                    attachment_per_mille: None,
                })
                .collect(),
        }
    }

    /// Lower normalized-per-mille is better. Inverting this would report the
    /// worst policy as the winner of every fixture, so pin the direction.
    #[test]
    fn lower_normalized_score_wins_the_fixture() {
        let protocol = protocol_over(&["f1"]);
        let per_fixture = vec![summary("f1", "good", 1000), summary("f1", "bad", 1500)];

        assert_eq!(
            fixture_outcomes(&protocol, &per_fixture, "good"),
            FixtureOutcomes {
                won: 1,
                tied: 0,
                lost: 0
            }
        );
        assert_eq!(
            fixture_outcomes(&protocol, &per_fixture, "bad"),
            FixtureOutcomes {
                won: 0,
                tied: 0,
                lost: 1
            }
        );
    }

    /// A one-per-mille gap is quantization noise, not a result. Counting it as
    /// a win would let rounding manufacture the number the report's claim rests
    /// on -- see [`TIE_BAND_PER_MILLE`] and [`crate::geomean`]'s note that
    /// summaries within ~1 per mille can swap under renormalization.
    #[test]
    fn a_one_per_mille_gap_is_a_tie_not_a_win() {
        let protocol = protocol_over(&["f1"]);
        let per_fixture = vec![summary("f1", "a", 1000), summary("f1", "b", 1001)];

        assert_eq!(
            fixture_outcomes(&protocol, &per_fixture, "a"),
            FixtureOutcomes {
                won: 0,
                tied: 1,
                lost: 0
            },
            "a 1-per-mille lead is noise, so it must not be counted as a win"
        );
        assert_eq!(
            fixture_outcomes(&protocol, &per_fixture, "b"),
            FixtureOutcomes {
                won: 0,
                tied: 1,
                lost: 0
            },
            "the same gap must not be counted as a loss for the other policy"
        );
    }

    /// The band is one unit wide, not a licence to blur real gaps: two per
    /// mille still decides a fixture.
    #[test]
    fn a_two_per_mille_gap_still_decides_the_fixture() {
        let protocol = protocol_over(&["f1"]);
        let per_fixture = vec![summary("f1", "a", 1000), summary("f1", "b", 1002)];

        assert_eq!(
            fixture_outcomes(&protocol, &per_fixture, "a"),
            FixtureOutcomes {
                won: 1,
                tied: 0,
                lost: 0
            }
        );
        assert_eq!(
            fixture_outcomes(&protocol, &per_fixture, "b"),
            FixtureOutcomes {
                won: 0,
                tied: 0,
                lost: 1
            }
        );
    }

    #[test]
    fn equal_best_scores_tie_for_everyone_sharing_them() {
        let protocol = protocol_over(&["f1"]);
        let per_fixture = vec![
            summary("f1", "a", 1000),
            summary("f1", "b", 1000),
            summary("f1", "c", 1200),
        ];

        for policy in ["a", "b"] {
            assert_eq!(
                fixture_outcomes(&protocol, &per_fixture, policy),
                FixtureOutcomes {
                    won: 0,
                    tied: 1,
                    lost: 0
                }
            );
        }
        assert_eq!(
            fixture_outcomes(&protocol, &per_fixture, "c"),
            FixtureOutcomes {
                won: 0,
                tied: 0,
                lost: 1
            }
        );
    }

    /// The case these counts exist for: one wide win carries the mean while the
    /// policy loses most fixtures.
    #[test]
    fn counts_are_tallied_per_fixture_not_pooled() {
        let protocol = protocol_over(&["f1", "f2", "f3"]);
        let per_fixture = vec![
            summary("f1", "spiky", 1000),
            summary("f1", "steady", 4000),
            summary("f2", "spiky", 1100),
            summary("f2", "steady", 1000),
            summary("f3", "spiky", 1100),
            summary("f3", "steady", 1000),
        ];

        assert_eq!(
            fixture_outcomes(&protocol, &per_fixture, "spiky"),
            FixtureOutcomes {
                won: 1,
                tied: 0,
                lost: 2
            }
        );
        assert_eq!(
            fixture_outcomes(&protocol, &per_fixture, "steady"),
            FixtureOutcomes {
                won: 2,
                tied: 0,
                lost: 1
            }
        );
    }

    /// A fixture the policy never ran is absent, not a loss.
    #[test]
    fn missing_cells_are_skipped() {
        let protocol = protocol_over(&["f1", "absent"]);
        let per_fixture = vec![summary("f1", "only", 1000)];

        assert_eq!(
            fixture_outcomes(&protocol, &per_fixture, "only"),
            FixtureOutcomes {
                won: 1,
                tied: 0,
                lost: 0
            }
        );
    }
}
