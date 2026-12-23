// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Synthetic-diagnostics selection loop: the real seeded operator selector
//! over stub arms, credited with scripted rewards through the same
//! cumulative ledger-summary path production uses — no domain in the loop.

use constraint_solver_core::{
    DestroyOperatorKind, EntityId, LnsOperatorAction, LnsOperatorSelector, Neighborhood,
    NeighborhoodSelector, OperatorCreditAssignment, OperatorRewardSummary,
    OperatorRewardSummaryObservation, OperatorSelectionPolicy, RewardSegment, SelectorId,
    UcbConfig,
};

use super::metrics::{
    adaptation_delay, effective_arm_ages, pull_shares_per_mille, selection_entropy_milli_bits,
};
use super::{
    SYNTHETIC_ARM_COUNT, SYNTHETIC_DIAGNOSTICS_SCHEMA, SyntheticRunConfig, SyntheticScenarioReport,
};
use crate::engine::ComparisonError;

/// Stub arm selector: always yields a minimal neighborhood so eligibility
/// never interferes with the policy dynamics under diagnosis.
#[derive(Clone, Debug)]
struct ScriptedArm {
    name: String,
}

impl NeighborhoodSelector<()> for ScriptedArm {
    fn selector_id(&self) -> &str {
        &self.name
    }

    fn select(&mut self, _problem: &(), _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        Some(Neighborhood::new(
            self.name.clone(),
            vec![EntityId::from("entity:synthetic")],
        ))
    }
}

fn build_selector(ucb: UcbConfig) -> Result<LnsOperatorSelector<()>, ComparisonError> {
    let mut selector = LnsOperatorSelector::new(
        "synthetic-ucb-diagnostics",
        OperatorSelectionPolicy::Ucb { config: ucb },
    );
    for arm in 0..SYNTHETIC_ARM_COUNT {
        let action = LnsOperatorAction::new(
            format!("op:arm:{arm}"),
            DestroyOperatorKind::domain(format!("destroy:arm:{arm}")),
        );
        let slot = constraint_solver_core::OperatorSelectionSlot::new(
            action,
            ScriptedArm {
                name: format!("arm:{arm}"),
            },
        )?;
        selector = selector.with_slot(slot)?;
    }
    Ok(selector)
}

/// Cumulative ledger summary for one arm's scripted reward history.
fn cumulative_summary(arm: usize, event_count: u64, quality: i64) -> OperatorRewardSummary {
    OperatorRewardSummary {
        credit: OperatorCreditAssignment {
            selector_id: None,
            destroy_family: Some(SelectorId::from(format!("destroy:arm:{arm}"))),
            producer_sampler: None,
            size_bucket: None,
            destroy_severity: None,
            repair_mode: None,
            repair_operator_id: None,
            repair_config_id: None,
            repair_budget: None,
            requested_scope_entity_count: None,
            dirty_region_count: None,
            requested_repair_candidate_count: None,
        },
        event_count,
        repaired_event_count: event_count,
        sampled_not_repaired_event_count: 0,
        quality_reward_sum: quality,
        reliability_reward_sum: 0,
        current_segment: RewardSegment {
            index: 0,
            event_count,
            quality_reward_sum: quality,
            reliability_reward_sum: 0,
            smoothed_quality_reward: quality,
            smoothed_reliability_reward: 0,
        },
    }
}

pub(super) fn run(config: SyntheticRunConfig) -> Result<SyntheticScenarioReport, ComparisonError> {
    let mut selector = build_selector(config.ucb)?;
    let mut pulls = [0_u64; SYNTHETIC_ARM_COUNT];
    let mut cumulative_quality = [0_i64; SYNTHETIC_ARM_COUNT];
    let mut cumulative_reward = 0_i64;
    let mut selections = Vec::new();
    for decision in 0..config.decisions {
        let Some(neighborhood) = selector.select(&(), decision, config.seed) else {
            break;
        };
        let evidence = neighborhood
            .operator_selection
            .as_ref()
            .ok_or(ComparisonError::SyntheticEvidenceMissing)?;
        let arm = evidence
            .selected_action()
            .operator_id
            .as_str()
            .strip_prefix("op:arm:")
            .and_then(|suffix| suffix.parse::<usize>().ok())
            .ok_or(ComparisonError::SyntheticEvidenceMissing)?;
        let arm_pull = pulls[arm];
        let reward = config
            .scenario
            .reward(arm, decision, arm_pull, config.decisions);
        cumulative_reward = cumulative_reward.saturating_add(reward);
        pulls[arm] = pulls[arm].saturating_add(1);
        cumulative_quality[arm] = cumulative_quality[arm].saturating_add(reward);
        selections.push(arm);
        let observation = selector.observe_reward_summary(&cumulative_summary(
            arm,
            pulls[arm],
            cumulative_quality[arm],
        ));
        debug_assert_eq!(
            observation,
            OperatorRewardSummaryObservation::Applied,
            "every scripted cumulative summary carries an unseen delta"
        );
    }
    let delay = config
        .scenario
        .switch_decision(config.decisions)
        .and_then(|switch| {
            adaptation_delay(
                &selections,
                SYNTHETIC_ARM_COUNT,
                switch,
                config.scenario.post_switch_best_arm(),
            )
        });
    Ok(SyntheticScenarioReport {
        report_schema: SYNTHETIC_DIAGNOSTICS_SCHEMA,
        scenario: config.scenario.label(),
        scheme: config.ucb.scheme_label(),
        seed: config.seed,
        decisions: config.decisions,
        coefficient_ppm: config.ucb.coefficient_ppm,
        decay_half_life_decisions: config
            .ucb
            .decay_half_life_decisions
            .map(std::num::NonZeroU64::get),
        epsilon_floor_per_mille: config.ucb.epsilon_floor_per_mille,
        cumulative_reward,
        adaptation_delay: delay,
        selection_entropy_milli_bits: selection_entropy_milli_bits(&pulls),
        effective_arm_age: effective_arm_ages(&selections, SYNTHETIC_ARM_COUNT),
        pull_shares_per_mille: pull_shares_per_mille(&pulls),
    })
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use super::super::{SyntheticRunConfig, SyntheticScenario, run_synthetic_scenario};
    use constraint_solver_core::UcbConfig;

    fn v1() -> UcbConfig {
        UcbConfig::robust_default()
    }

    fn v2(half_life: u64) -> UcbConfig {
        UcbConfig {
            decay_half_life_decisions: NonZeroU64::new(half_life),
            ..UcbConfig::robust_default()
        }
    }

    fn run(
        scenario: SyntheticScenario,
        ucb: UcbConfig,
        seed: u64,
    ) -> super::SyntheticScenarioReport {
        run_synthetic_scenario(SyntheticRunConfig {
            scenario,
            decisions: 600,
            seed,
            ucb,
        })
        .expect("synthetic run must succeed")
    }

    #[test]
    fn runs_replay_identically_for_the_same_seed_and_config() {
        let first = run(SyntheticScenario::AbruptReversal, v2(100), 7);
        let second = run(SyntheticScenario::AbruptReversal, v2(100), 7);
        assert_eq!(first, second);
    }

    #[test]
    fn abrupt_reversal_v2_recovers_where_v1_locks_in() {
        // After the reversal, the
        // lifetime-mean v1 policy keeps the stale best arm; a finite
        // half-life forgets the pre-switch evidence and adopts the new best
        // arm within a small multiple of the half-life.
        for seed in [7_u64, 17, 31] {
            let stale = run(SyntheticScenario::AbruptReversal, v1(), seed);
            let adaptive = run(SyntheticScenario::AbruptReversal, v2(100), seed);
            let adaptive_delay = adaptive
                .adaptation_delay
                .expect("finite half-life must adapt after the reversal");
            assert!(
                adaptive_delay <= 300,
                "v2 adaptation delay {adaptive_delay} must stay within the post-switch horizon"
            );
            match stale.adaptation_delay {
                None => {}
                Some(stale_delay) => assert!(
                    stale_delay > adaptive_delay,
                    "v1 (delay {stale_delay}) must adapt strictly slower than v2 \
                     (delay {adaptive_delay}) at seed {seed}"
                ),
            }
            assert!(
                adaptive.cumulative_reward > stale.cumulative_reward,
                "v2 reward {} must beat locked-in v1 reward {} at seed {seed}",
                adaptive.cumulative_reward,
                stale.cumulative_reward
            );
        }
    }

    #[test]
    fn stationary_dominant_bounds_the_cost_of_forgetting() {
        // Forgetting a genuinely dominant arm must cost at most 10% of the
        // stationary cumulative reward at the calibration-grid half-life.
        for seed in [7_u64, 17, 31] {
            let stationary = run(SyntheticScenario::StationaryDominant, v1(), seed);
            let forgetting = run(SyntheticScenario::StationaryDominant, v2(330), seed);
            assert!(
                forgetting.cumulative_reward.saturating_mul(10)
                    >= stationary.cumulative_reward.saturating_mul(9),
                "forgetting cost too high at seed {seed}: v2 {} vs v1 {}",
                forgetting.cumulative_reward,
                stationary.cumulative_reward
            );
        }
    }

    #[test]
    fn all_equal_selection_stays_high_entropy() {
        let report = run(SyntheticScenario::AllEqual, v1(), 7);
        assert!(
            report.selection_entropy_milli_bits >= 1_500,
            "all-equal arms should stay near-uniform, got {} milli-bits",
            report.selection_entropy_milli_bits
        );
    }

    #[test]
    fn rejects_undeployable_configurations_through_the_real_rules() {
        let error = run_synthetic_scenario(SyntheticRunConfig {
            scenario: SyntheticScenario::AllEqual,
            decisions: 10,
            seed: 7,
            ucb: UcbConfig {
                epsilon_floor_per_mille: 201,
                ..UcbConfig::robust_default()
            },
        })
        .expect_err("out-of-range epsilon must be rejected");
        assert!(matches!(
            error,
            crate::engine::ComparisonError::InvalidTuningConfig { .. }
        ));
    }
}
