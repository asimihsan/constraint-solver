// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Integer-only diagnostics metrics: fixed-point base-2 entropy, per-mille
//! pull shares, trailing-window modal-arm adaptation delay, and arm ages.

use super::ADAPTATION_WINDOW;

const LOG2_ONE_Q32: u128 = 1_u128 << 32_u32;

/// `round_down(1000 * log2(numerator / denominator))` for
/// `numerator >= denominator >= 1`, via ten square-and-shift fractional
/// bits in Q32 fixed point (deterministic, float-free; error well under one
/// milli-bit at the diagnostic scale).
fn log2_milli_bits(numerator: u64, denominator: u64) -> u64 {
    debug_assert!(
        denominator >= 1 && numerator >= denominator,
        "log2 ratio must be at least one"
    );
    let mut value_q32 = (u128::from(numerator) << 32_u32)
        .checked_div(u128::from(denominator))
        .unwrap_or(LOG2_ONE_Q32);
    let mut integer_bits = 0_u64;
    while value_q32 >= LOG2_ONE_Q32 << 1_u32 {
        value_q32 >>= 1_u32;
        integer_bits = integer_bits.saturating_add(1);
    }
    let mut fraction = 0_u64;
    for _bit in 0_u32..10 {
        fraction <<= 1_u32;
        value_q32 = (value_q32.saturating_mul(value_q32)) >> 32_u32;
        if value_q32 >= LOG2_ONE_Q32 << 1_u32 {
            value_q32 >>= 1_u32;
            fraction |= 1;
        }
    }
    integer_bits
        .saturating_mul(1_000)
        .saturating_add(fraction.saturating_mul(1_000) >> 10_u32)
}

/// Selection entropy over pull counts, in milli-bits.
pub(super) fn selection_entropy_milli_bits(pulls: &[u64]) -> u64 {
    let total: u64 = pulls.iter().copied().sum();
    if total == 0 {
        return 0;
    }
    let mut entropy = 0_u64;
    for count in pulls.iter().copied().filter(|count| *count > 0) {
        // p * log2(1/p) = (count / total) * log2(total / count).
        let term = log2_milli_bits(total, count)
            .saturating_mul(count)
            .checked_div(total)
            .unwrap_or(0);
        entropy = entropy.saturating_add(term);
    }
    entropy
}

/// Per-arm pull shares in per-mille of all decisions.
pub(super) fn pull_shares_per_mille(pulls: &[u64]) -> Vec<u64> {
    let total: u64 = pulls.iter().copied().sum();
    pulls
        .iter()
        .map(|count| {
            count
                .saturating_mul(1_000)
                .checked_div(total.max(1))
                .unwrap_or(0)
        })
        .collect()
}

/// Decisions since each arm was last selected; `decisions` when never.
pub(super) fn effective_arm_ages(selections: &[usize], arms: usize) -> Vec<u64> {
    let decisions = u64::try_from(selections.len()).unwrap_or(u64::MAX);
    (0..arms)
        .map(|arm| {
            selections
                .iter()
                .rposition(|selected| *selected == arm)
                .and_then(|position| {
                    let last_selected = u64::try_from(position).ok()?;
                    decisions.checked_sub(last_selected.saturating_add(1))
                })
                .unwrap_or(decisions)
        })
        .collect()
}

/// First decision index at or after `switch` where `target_arm` is the
/// strict modal selection over the trailing [`ADAPTATION_WINDOW`]
/// selections; the delay is that index minus `switch`.
pub(super) fn adaptation_delay(
    selections: &[usize],
    arms: usize,
    switch: u64,
    target_arm: usize,
) -> Option<u64> {
    let switch_index = usize::try_from(switch).ok()?;
    for end in switch_index.max(ADAPTATION_WINDOW)..=selections.len() {
        let window = selections.get(end.saturating_sub(ADAPTATION_WINDOW)..end)?;
        let mut counts = vec![0_u64; arms];
        for arm in window {
            if let Some(count) = counts.get_mut(*arm) {
                *count = count.saturating_add(1);
            }
        }
        let target_count = counts.get(target_arm).copied()?;
        let strict_modal = counts
            .iter()
            .enumerate()
            .all(|(arm, count)| arm == target_arm || *count < target_count);
        if strict_modal {
            let end_decision = u64::try_from(end).ok()?;
            return Some(end_decision.saturating_sub(switch));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entropy_is_zero_for_pure_and_maximal_for_uniform() {
        assert_eq!(selection_entropy_milli_bits(&[100, 0, 0, 0]), 0);
        let uniform = selection_entropy_milli_bits(&[25, 25, 25, 25]);
        assert!(
            (1_990..=2_000).contains(&uniform),
            "uniform four-arm entropy should be ~2000 milli-bits, got {uniform}"
        );
        let skewed = selection_entropy_milli_bits(&[97, 1, 1, 1]);
        assert!(
            skewed < uniform && skewed > 0,
            "skewed entropy {skewed} must sit strictly between 0 and uniform {uniform}"
        );
    }

    #[test]
    fn pull_shares_and_ages_are_index_aligned() {
        let selections = [0_usize, 1, 0, 2, 0];
        assert_eq!(pull_shares_per_mille(&[3, 1, 1, 0]), vec![600, 200, 200, 0]);
        assert_eq!(effective_arm_ages(&selections, 4), vec![0, 3, 1, 5]);
    }

    #[test]
    fn adaptation_delay_detects_a_modal_flip_after_the_switch() {
        // 100 selections of arm 0, then 100 of arm 1: with a 50-wide window,
        // arm 1 becomes strictly modal 26 decisions after the switch.
        let mut selections = vec![0_usize; 100];
        selections.extend(std::iter::repeat_n(1_usize, 100));
        assert_eq!(adaptation_delay(&selections, 4, 100, 1), Some(26));
        assert_eq!(
            adaptation_delay(&[0_usize; 200], 4, 100, 1),
            None,
            "an arm that is never selected can never become modal"
        );
    }
}
