// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shared native/browser fixture for canonical LNS configuration discovery.

#![expect(
    clippy::expect_used,
    clippy::redundant_pub_crate,
    reason = "cross-target proof fixtures fail loudly and expose bounded helpers"
)]

use std::{collections::BTreeMap, num::NonZeroU64};

use constraint_solver_core::{
    DirichletClassPriors, DirichletPriorTable, DirichletTsConfig, EvaluationStatus,
    LNS_CONFIG_COMMON_USIZE_MAX, LnsArchiveInsertionPolicy, LnsArchiveSelectionPolicy,
    LnsEvidenceKind, LnsFinalStatePolicy, LnsOperatorId, LnsRunLimit, LnsSearchConfig,
    MultiLevelAcceptancePolicyConfig, MultiLevelAcceptanceThresholds, MultiLevelScore,
    OperatorSelectionDebugMode, OperatorSelectionPolicy, PreLnsOperatorScheduleEntry,
    PreLnsOutcomeAction, ProposalRefinementOutcomeAction, ProposalRefinementScheduleEntry,
    ScoreLevelId, ScoreSchema, SegmentedRouletteConfig, StateFingerprint, TabuKey, UcbConfig,
};
use sha2::{Digest as _, Sha256};
use std::fmt::Write as _;

pub(super) fn canonical_discovery_schema_json() -> Vec<u8> {
    LnsSearchConfig::discovery_schema()
        .expect("discovery schema is valid")
        .canonical_json()
        .expect("discovery schema serializes")
}

pub(super) fn canonical_discovery_schema_sha256() -> String {
    Sha256::digest(canonical_discovery_schema_json())
        .iter()
        .fold(String::with_capacity(64), |mut encoded, byte| {
            write!(&mut encoded, "{byte:02x}").expect("writing to String is infallible");
            encoded
        })
}

pub(super) fn canonical_resolved_matrix_json() -> Vec<u8> {
    let envelopes = discovery_matrix()
        .iter()
        .map(|config| {
            config
                .validate()
                .expect("matrix config validates")
                .resolved_discovery()
                .expect("matrix config resolves")
        })
        .collect::<Vec<_>>();
    serde_json::to_vec(&envelopes).expect("resolved discovery matrix serializes")
}

pub(super) fn discovery_matrix_is_internally_consistent() -> bool {
    discovery_matrix().iter().all(|config| {
        let Ok(validated) = config.validate() else {
            return false;
        };
        let Ok(discovery) = validated.resolved_discovery() else {
            return false;
        };
        discovery.source_config_sha256() == validated.sha256_hex()
            && discovery.canonical_json().is_ok()
            && discovery.sha256_hex().is_ok()
    })
}

pub(super) fn discovery_matrix() -> Vec<LnsSearchConfig> {
    let mut configs = run_limit_configs();
    configs.extend(selection_configs());
    configs.extend(acceptance_configs());
    configs.extend(final_state_configs());
    configs.extend(archive_configs());
    configs.extend(evidence_configs());
    configs.extend(pre_lns_outcome_configs());
    configs.extend(proposal_refinement_outcome_configs());
    configs.push(populated_config());
    configs.push(platform_boundary_config());
    configs
}

fn run_limit_configs() -> Vec<LnsSearchConfig> {
    run_limit_inventory()
        .into_iter()
        .map(|limit| {
            let mut config = LnsSearchConfig::synthetic(0x100, 37);
            config.termination.limit = limit;
            config
        })
        .collect()
}

fn run_limit_inventory() -> [LnsRunLimit; 2] {
    let values = [
        LnsRunLimit::DeterministicIterations {
            seed: 0x100,
            max_iterations: 37,
        },
        LnsRunLimit::PreviewWallClock {
            seed: 0x101,
            max_milliseconds: 250,
        },
    ];
    for value in &values {
        match value {
            LnsRunLimit::DeterministicIterations { .. } | LnsRunLimit::PreviewWallClock { .. } => {}
        }
    }
    values
}

fn selection_configs() -> Vec<LnsSearchConfig> {
    selection_policy_inventory()
        .into_iter()
        .flat_map(|policy| {
            let policy_index = selection_policy_index(&policy);
            debug_mode_inventory()
                .into_iter()
                .map(debug_mode_with_index)
                .map(move |(debug_index, debug_mode)| {
                    let mut config = LnsSearchConfig::synthetic(
                        0x200 + u64::try_from(policy_index * 3 + debug_index).expect("small index"),
                        9,
                    );
                    config.neighborhood.operator_selection = policy.clone();
                    config.neighborhood.debug_mode = debug_mode;
                    config
                })
        })
        .collect()
}

/// Compile-time guards that every policy-config field reaches this fixture.
///
/// Each pattern is exhaustive (no `..`), so **adding a field to any of these
/// configs fails to compile here** until someone decides what value the
/// discovery matrix should give it. That obligation is the whole point: the
/// generic serde-leaf oracle
/// (`all_variant_matrix_matches_serde_leaf_oracle_one_for_one`) compares
/// *serialized* leaves against discovery occurrences, so it can only see a field
/// the fixture actually sets. Guarding here chains the two together:
///
/// > new field -> fixture will not compile -> a value is set -> the field
/// > serializes -> the oracle compares it to the schema -> a missing
/// > `Field::ALL` variant fails loudly.
///
/// Guarding the discovery enum instead would only force someone to *look* at
/// that file. This forces the evidence to exist. `class_priors` shipped absent
/// from the discovery contract precisely because the fixture left it `None`:
/// with no serialized leaf, the oracle had nothing to compare and passed.
#[expect(
    clippy::unneeded_field_pattern,
    reason = "clippy suggests collapsing these to `..`, which would silently \
              delete the entire guarantee: `..` accepts any future field, and \
              being exhaustive is the whole point. The wildcards are load-bearing"
)]
mod fixture_completeness {
    use super::{DirichletTsConfig, SegmentedRouletteConfig, UcbConfig};

    pub(super) const fn dirichlet_ts(config: &DirichletTsConfig) {
        let DirichletTsConfig {
            cold_start_min_pulls: _,
            decay_half_life_decisions: _,
            class_priors: _,
        } = config;
    }

    pub(super) const fn ucb(config: UcbConfig) {
        let UcbConfig {
            coefficient_ppm: _,
            cold_start_min_pulls: _,
            decay_half_life_decisions: _,
            epsilon_floor_per_mille: _,
        } = config;
    }

    pub(super) const fn segmented_roulette(config: SegmentedRouletteConfig) {
        let SegmentedRouletteConfig {
            segment_length: _,
            decay_per_mille: _,
            initial_weight: _,
            minimum_weight: _,
            minimum_probability_per_mille: _,
            quality_importance_per_mille: _,
            reliability_importance_per_mille: _,
        } = config;
    }
}

/// A non-default prior table for the discovery matrix.
///
/// The `class_priors: None` entry below alone left the one-for-one serde-leaf
/// oracle with no `class_priors` leaf to compare, so it passed while the field
/// was entirely absent from the discovery contract. A fixture that never sets a
/// field cannot prove the field is published.
///
/// Every tier populated, and two entries in the map tiers -- deliberately. Each
/// entry exists to make a different plausible publisher bug fail:
/// a single-family table cannot distinguish a correct publisher from one that
/// publishes only the first entry; a zero default lets a publisher that drops
/// the default look correct; and with no `by_operator` entry the operator tier
/// could vanish from the contract exactly as `class_priors` itself once did.
fn matrix_class_priors() -> DirichletPriorTable {
    let mut shatter = [0_u64; 9];
    shatter[0] = 250;
    shatter[3] = 1_500;
    let mut ruin = [0_u64; 9];
    ruin[1] = 750;
    let mut fallback = [0_u64; 9];
    fallback[2] = 100;
    let mut favoured = [0_u64; 9];
    favoured[0] = 2_000;

    DirichletPriorTable::uniform()
        .with_default(DirichletClassPriors::new(fallback).expect("fixture prior is within the cap"))
        .with_family(
            "destroy:graph-shatter",
            DirichletClassPriors::new(shatter).expect("fixture prior is within the cap"),
        )
        .with_family(
            "destroy:random-ruin",
            DirichletClassPriors::new(ruin).expect("fixture prior is within the cap"),
        )
        .with_operator(
            "op:graph-shatter-deep",
            DirichletClassPriors::new(favoured).expect("fixture prior is within the cap"),
        )
}

fn selection_policy_inventory() -> [OperatorSelectionPolicy; 7] {
    // Force the guards above to be evaluated: an uninvoked guard is decoration.
    for policy in policies() {
        match policy {
            OperatorSelectionPolicy::DirichletTs { config } => {
                fixture_completeness::dirichlet_ts(&config);
            }
            OperatorSelectionPolicy::Ucb { config } => fixture_completeness::ucb(config),
            OperatorSelectionPolicy::SegmentedRoulette { config } => {
                fixture_completeness::segmented_roulette(config);
            }
            OperatorSelectionPolicy::UniformRandom
            | OperatorSelectionPolicy::RoundRobin
            | OperatorSelectionPolicy::StaticWeighted => {}
        }
    }
    policies()
}

fn policies() -> [OperatorSelectionPolicy; 7] {
    [
        OperatorSelectionPolicy::UniformRandom,
        OperatorSelectionPolicy::RoundRobin,
        OperatorSelectionPolicy::StaticWeighted,
        OperatorSelectionPolicy::SegmentedRoulette {
            config: SegmentedRouletteConfig {
                segment_length: NonZeroU64::new(19).expect("nonzero"),
                decay_per_mille: 875,
                initial_weight: std::num::NonZeroU32::new(17).expect("nonzero"),
                minimum_weight: std::num::NonZeroU32::new(3).expect("nonzero"),
                minimum_probability_per_mille: 21,
                quality_importance_per_mille: 630,
                reliability_importance_per_mille: 370,
            },
        },
        OperatorSelectionPolicy::Ucb {
            config: UcbConfig {
                coefficient_ppm: 275_000,
                cold_start_min_pulls: std::num::NonZeroU64::new(3).expect("nonzero"),
                decay_half_life_decisions: Some(std::num::NonZeroU64::new(329).expect("nonzero")),
                epsilon_floor_per_mille: 20,
            },
        },
        OperatorSelectionPolicy::DirichletTs {
            config: DirichletTsConfig {
                cold_start_min_pulls: std::num::NonZeroU64::new(2).expect("nonzero"),
                decay_half_life_decisions: Some(std::num::NonZeroU64::new(512).expect("nonzero")),
                class_priors: None,
            },
        },
        // The same policy carrying a prior: this is the occurrence that makes
        // the serde-leaf oracle actually exercise `class_priors`.
        OperatorSelectionPolicy::DirichletTs {
            config: DirichletTsConfig {
                cold_start_min_pulls: std::num::NonZeroU64::new(2).expect("nonzero"),
                decay_half_life_decisions: None,
                class_priors: Some(matrix_class_priors()),
            },
        },
    ]
}

const fn debug_mode_inventory() -> [OperatorSelectionDebugMode; 3] {
    [
        OperatorSelectionDebugMode::None,
        OperatorSelectionDebugMode::ForceRoundRobin,
        OperatorSelectionDebugMode::ForceStaticWeighted,
    ]
}

const fn selection_policy_index(policy: &OperatorSelectionPolicy) -> usize {
    match policy {
        OperatorSelectionPolicy::UniformRandom => 0,
        OperatorSelectionPolicy::RoundRobin => 1,
        OperatorSelectionPolicy::StaticWeighted => 2,
        OperatorSelectionPolicy::SegmentedRoulette { .. } => 3,
        OperatorSelectionPolicy::Ucb { .. } => 4,
        OperatorSelectionPolicy::DirichletTs { .. } => 5,
    }
}

const fn debug_mode_with_index(
    debug_mode: OperatorSelectionDebugMode,
) -> (usize, OperatorSelectionDebugMode) {
    let index = match debug_mode {
        OperatorSelectionDebugMode::None => 0,
        OperatorSelectionDebugMode::ForceRoundRobin => 1,
        OperatorSelectionDebugMode::ForceStaticWeighted => 2,
    };
    (index, debug_mode)
}

fn acceptance_configs() -> Vec<LnsSearchConfig> {
    acceptance_inventory()
        .into_iter()
        .map(|acceptance| {
            let index = acceptance_policy_index(&acceptance);
            let mut config =
                LnsSearchConfig::synthetic(0x300 + u64::try_from(index).expect("small index"), 11);
            config.trajectory.acceptance = acceptance;
            config
        })
        .collect()
}

const fn acceptance_inventory() -> [MultiLevelAcceptancePolicyConfig; 3] {
    [
        MultiLevelAcceptancePolicyConfig::Greedy,
        MultiLevelAcceptancePolicyConfig::NotWorse,
        MultiLevelAcceptancePolicyConfig::Late { history_len: 11 },
    ]
}

const fn acceptance_policy_index(policy: &MultiLevelAcceptancePolicyConfig) -> usize {
    match policy {
        MultiLevelAcceptancePolicyConfig::Greedy => 0,
        MultiLevelAcceptancePolicyConfig::NotWorse => 1,
        MultiLevelAcceptancePolicyConfig::Late { .. } => 2,
    }
}

fn final_state_configs() -> Vec<LnsSearchConfig> {
    final_state_inventory()
        .into_iter()
        .enumerate()
        .map(|(index, policy)| {
            let mut config =
                LnsSearchConfig::synthetic(0x380 + u64::try_from(index).expect("small index"), 11);
            config.trajectory.final_state_policy = policy;
            config
        })
        .collect()
}

fn final_state_inventory() -> [LnsFinalStatePolicy; 2] {
    let values = [
        LnsFinalStatePolicy::LastAccepted,
        LnsFinalStatePolicy::RestoreBestKnown,
    ];
    for value in values {
        match value {
            LnsFinalStatePolicy::LastAccepted | LnsFinalStatePolicy::RestoreBestKnown => {}
        }
    }
    values
}

fn archive_configs() -> Vec<LnsSearchConfig> {
    let mut configs = Vec::new();
    for insertion in archive_insertion_inventory() {
        for selection in archive_selection_inventory() {
            let mut config = LnsSearchConfig::synthetic(0x400, 13);
            config.restart.archive.capacity = 7;
            config
                .restart
                .archive
                .restart_after_non_improving_iterations = 5;
            config.restart.archive.insertion_policy = insertion;
            config.restart.archive.selection_policy = selection;
            configs.push(config);
        }
    }
    configs
}

fn archive_insertion_inventory() -> [LnsArchiveInsertionPolicy; 2] {
    let values = [
        LnsArchiveInsertionPolicy::BestScoreThenDiversity,
        LnsArchiveInsertionPolicy::BestScoreOnly,
    ];
    for value in values {
        match value {
            LnsArchiveInsertionPolicy::BestScoreThenDiversity
            | LnsArchiveInsertionPolicy::BestScoreOnly => {}
        }
    }
    values
}

fn archive_selection_inventory() -> [LnsArchiveSelectionPolicy; 3] {
    let values = [
        LnsArchiveSelectionPolicy::BestScoreThenOldest,
        LnsArchiveSelectionPolicy::RoundRobinElite,
        LnsArchiveSelectionPolicy::SeededRandomElite,
    ];
    for value in values {
        match value {
            LnsArchiveSelectionPolicy::BestScoreThenOldest
            | LnsArchiveSelectionPolicy::RoundRobinElite
            | LnsArchiveSelectionPolicy::SeededRandomElite => {}
        }
    }
    values
}

fn evidence_configs() -> Vec<LnsSearchConfig> {
    evidence_inventory()
        .into_iter()
        .enumerate()
        .map(|(index, kind)| {
            let mut config =
                LnsSearchConfig::synthetic(0x480 + u64::try_from(index).expect("small index"), 13);
            config.evidence.kind = kind;
            config
        })
        .collect()
}

fn evidence_inventory() -> [LnsEvidenceKind; 2] {
    let values = [
        LnsEvidenceKind::SyntheticFixture,
        LnsEvidenceKind::RealRuntime,
    ];
    for value in values {
        match value {
            LnsEvidenceKind::SyntheticFixture | LnsEvidenceKind::RealRuntime => {}
        }
    }
    values
}

fn pre_lns_outcome_configs() -> Vec<LnsSearchConfig> {
    pre_lns_outcome_inventory()
        .into_iter()
        .enumerate()
        .map(|(index, action)| {
            let mut config =
                LnsSearchConfig::synthetic(0x4a0 + u64::try_from(index).expect("small index"), 13);
            let mut entry = PreLnsOperatorScheduleEntry::enabled("pre-lns.inventory".into(), 1, 1);
            entry.outcomes.unsupported = action;
            entry.outcomes.work_exhausted = action;
            entry.outcomes.failed = action;
            config.pre_lns_operators.entries = vec![entry];
            config
        })
        .collect()
}

fn pre_lns_outcome_inventory() -> [PreLnsOutcomeAction; 2] {
    let values = [
        PreLnsOutcomeAction::ContinueSchedule,
        PreLnsOutcomeAction::TerminateRun,
    ];
    for value in values {
        match value {
            PreLnsOutcomeAction::ContinueSchedule | PreLnsOutcomeAction::TerminateRun => {}
        }
    }
    values
}

fn proposal_refinement_outcome_configs() -> Vec<LnsSearchConfig> {
    proposal_refinement_outcome_inventory()
        .into_iter()
        .enumerate()
        .map(|(index, action)| {
            let mut config =
                LnsSearchConfig::synthetic(0x4c0 + u64::try_from(index).expect("small index"), 13);
            let mut entry =
                ProposalRefinementScheduleEntry::enabled("refiner.inventory".into(), 1, 1);
            entry.outcomes.unsupported = action;
            entry.outcomes.work_exhausted = action;
            entry.outcomes.failed = action;
            config.proposal_refiners.entries = vec![entry];
            config
        })
        .collect()
}

fn proposal_refinement_outcome_inventory() -> [ProposalRefinementOutcomeAction; 4] {
    let values = [
        ProposalRefinementOutcomeAction::DropInput,
        ProposalRefinementOutcomeAction::PassThroughInput,
        ProposalRefinementOutcomeAction::RollbackLayerAndPassThrough,
        ProposalRefinementOutcomeAction::TerminateRun,
    ];
    for value in values {
        match value {
            ProposalRefinementOutcomeAction::DropInput
            | ProposalRefinementOutcomeAction::PassThroughInput
            | ProposalRefinementOutcomeAction::RollbackLayerAndPassThrough
            | ProposalRefinementOutcomeAction::TerminateRun => {}
        }
    }
    values
}

fn populated_config() -> LnsSearchConfig {
    let mut config = LnsSearchConfig::synthetic(0x500, 23);
    config.neighborhood.phase_exploration.startup_iterations = 3;
    config.neighborhood.phase_exploration.restart_iterations = 4;
    config.neighborhood.phase_exploration.max_sequence_depth = 7;
    config
        .neighborhood
        .phase_exploration
        .operator_repeat_attempts = 5;
    config.neighborhood.phase_exploration.acceptance_thresholds = Some(thresholds());
    config.memory.repeat_window = 8;
    config.memory.tabu_tenure = 6;
    config.memory.initial_tabu_keys = vec![TabuKey::State(StateFingerprint::from("state.a:b"))];
    config.checkpoint.completed_iterations = Some(17);
    config.evidence.kind = LnsEvidenceKind::RealRuntime;
    config.evidence.max_final_violations = 29;
    config.pre_lns_operators.entries = vec![PreLnsOperatorScheduleEntry::enabled(
        LnsOperatorId::from("seed.with.dots"),
        2,
        3,
    )];
    let mut refiner =
        ProposalRefinementScheduleEntry::enabled(LnsOperatorId::from("refine/with/slashes"), 3, 5);
    refiner.outcomes.unsupported = ProposalRefinementOutcomeAction::DropInput;
    refiner.outcomes.work_exhausted = ProposalRefinementOutcomeAction::RollbackLayerAndPassThrough;
    refiner.outcomes.failed = ProposalRefinementOutcomeAction::TerminateRun;
    config.proposal_refiners.entries = vec![refiner];
    config.termination.target_score = Some(
        MultiLevelScore::from_values(score_schema(), [0, 4, 9])
            .expect("target matches schema")
            .evaluated(EvaluationStatus::ModelFeasible),
    );
    config
}

fn thresholds() -> MultiLevelAcceptanceThresholds {
    MultiLevelAcceptanceThresholds::new(
        &score_schema(),
        BTreeMap::from([
            (ScoreLevelId::from("regressions"), 1),
            (ScoreLevelId::from("hard.failures"), 3),
            (ScoreLevelId::from("soft/cost"), 13),
        ]),
    )
    .expect("thresholds exactly cover schema")
}

fn score_schema() -> ScoreSchema {
    ScoreSchema::new(
        "fixture:discovery",
        1,
        ["regressions", "hard.failures", "soft/cost"],
    )
    .expect("score schema is valid")
}

fn platform_boundary_config() -> LnsSearchConfig {
    let mut config = LnsSearchConfig::synthetic(0x600, 1);
    let boundary = usize::try_from(LNS_CONFIG_COMMON_USIZE_MAX)
        .expect("all supported targets represent common boundary");
    config.evidence.max_final_violations = LNS_CONFIG_COMMON_USIZE_MAX;
    config.memory.repeat_window = boundary;
    config.restart.archive.capacity = boundary;
    config.trajectory.acceptance = MultiLevelAcceptancePolicyConfig::Late {
        history_len: boundary,
    };
    config
}
