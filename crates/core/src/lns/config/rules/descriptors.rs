// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Stable registry for executable configuration constraints.

use super::super::{
    LnsConfigConstraintDescriptor, LnsConfigConstraintId, LnsConfigConstraintKind,
    LnsConfigConstraintOperand, LnsConfigConstraintOperandRole as Role, LnsConfigPath,
    LnsConfigPathSegment as Segment,
};

macro_rules! define_lns_config_rules {
    ($($variant:ident),+ $(,)?) => {
        /// Solver-owned rule keys used by executable validation and authoring discovery.
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        #[expect(
            clippy::redundant_pub_crate,
            reason = "the parent rules module re-exports this registry to sibling discovery projections"
        )]
        pub(crate) enum LnsConfigRule {
            $($variant),+
        }

        impl LnsConfigRule {
            const ALL: &'static [Self] = &[$(Self::$variant),+];
        }
    };
}

define_lns_config_rules!(
    ScalarInclusiveRange,
    VariantActivation,
    ArchiveRestartRequiresCapacity,
    MinimumWeightAtMostInitial,
    DraftAttemptsCoverOutputs,
    EnabledOutputPositive,
    StableIdNonEmpty,
    StableIdUnique,
    RefinementMultiplicityFitsU64,
    ModelFeasibleTarget,
    ThresholdScoreSchemaCoverage,
    PlatformStableCount,
    CheckpointTruncation,
);

impl LnsConfigRule {
    /// Returns the stable public identity attached to this executable rule.
    pub(crate) fn id(self) -> LnsConfigConstraintId {
        LnsConfigConstraintId::new(self.metadata().0)
    }

    const fn metadata(self) -> (&'static str, LnsConfigConstraintKind, &'static str) {
        match self {
            Self::ScalarInclusiveRange => (
                "lns-config/scalar-inclusive-range",
                LnsConfigConstraintKind::ScalarInclusiveRange,
                "the configured scalar lies in its inclusive legal range",
            ),
            Self::VariantActivation => (
                "lns-config/variant-activation",
                LnsConfigConstraintKind::VariantActivation,
                "the field is meaningful only for its declared active variant",
            ),
            Self::ArchiveRestartRequiresCapacity => (
                "lns-config/archive-restart-requires-capacity",
                LnsConfigConstraintKind::ArchiveRestartRequiresCapacity,
                "archive-backed restart requires positive archive capacity",
            ),
            Self::MinimumWeightAtMostInitial => (
                "lns-config/minimum-weight-at-most-initial",
                LnsConfigConstraintKind::MinimumWeightAtMostInitial,
                "segmented-roulette minimum weight does not exceed its initial weight",
            ),
            Self::DraftAttemptsCoverOutputs => (
                "lns-config/draft-attempts-cover-outputs",
                LnsConfigConstraintKind::DraftAttemptsCoverOutputs,
                "draft-attempt capacity covers the enabled retained-output maximum",
            ),
            Self::EnabledOutputPositive => (
                "lns-config/enabled-output-positive",
                LnsConfigConstraintKind::EnabledOutputPositive,
                "an enabled schedule entry retains at least one output",
            ),
            Self::StableIdNonEmpty => (
                "lns-config/stable-id-nonempty",
                LnsConfigConstraintKind::StableIdNonEmpty,
                "each configured schedule stable ID is nonempty",
            ),
            Self::StableIdUnique => (
                "lns-config/stable-id-unique",
                LnsConfigConstraintKind::StableIdUnique,
                "stable IDs are unique within each ordered schedule",
            ),
            Self::RefinementMultiplicityFitsU64 => (
                "lns-config/refinement-multiplicity-fits-u64",
                LnsConfigConstraintKind::RefinementMultiplicityFitsU64,
                "composed enabled refinement multiplicity fits in u64",
            ),
            Self::ModelFeasibleTarget => (
                "lns-config/model-feasible-target",
                LnsConfigConstraintKind::ModelFeasibleTarget,
                "a configured termination target is model feasible",
            ),
            Self::ThresholdScoreSchemaCoverage => (
                "lns-config/threshold-score-schema-coverage",
                LnsConfigConstraintKind::ThresholdScoreSchemaCoverage,
                "acceptance thresholds exactly cover their score schema",
            ),
            Self::PlatformStableCount => (
                "lns-config/platform-stable-count",
                LnsConfigConstraintKind::PlatformStableCount,
                "the count is representable on native and wasm32 targets",
            ),
            Self::CheckpointTruncation => (
                "lns-config/checkpoint-truncation",
                LnsConfigConstraintKind::CheckpointTruncation,
                "a shorter checkpoint truncates the deterministic iteration horizon",
            ),
        }
    }

    fn descriptor(self) -> LnsConfigConstraintDescriptor {
        let (_, kind, description) = self.metadata();
        LnsConfigConstraintDescriptor::new(self.id(), kind, description)
            .with_operands(self.operands())
    }

    fn operands(self) -> Vec<LnsConfigConstraintOperand> {
        match self {
            Self::ArchiveRestartRequiresCapacity => vec![
                operand(&["restart", "archive", "capacity"], Role::Capacity),
                operand(
                    &[
                        "restart",
                        "archive",
                        "restart_after_non_improving_iterations",
                    ],
                    Role::Trigger,
                ),
            ],
            Self::MinimumWeightAtMostInitial => vec![
                segmented_operand("minimum_weight", Role::Minimum),
                segmented_operand("initial_weight", Role::Maximum),
            ],
            Self::DraftAttemptsCoverOutputs => schedule_operands(false),
            Self::EnabledOutputPositive => schedule_operands(true),
            Self::RefinementMultiplicityFitsU64 => vec![
                schedule_root_operand("proposal_refiners", Role::Schedule),
                schedule_operand("proposal_refiners", "enabled", Role::EnablingField),
                schedule_operand(
                    "proposal_refiners",
                    "max_outputs_per_input",
                    Role::RetainedOutput,
                ),
            ],
            Self::CheckpointTruncation => vec![
                variant_operand(
                    &["termination", "limit"],
                    "deterministic-iterations",
                    "max_iterations",
                    Role::RunHorizon,
                ),
                operand(&["checkpoint", "completed_iterations"], Role::Checkpoint),
            ],
            Self::ScalarInclusiveRange
            | Self::VariantActivation
            | Self::StableIdNonEmpty
            | Self::StableIdUnique
            | Self::ModelFeasibleTarget
            | Self::ThresholdScoreSchemaCoverage
            | Self::PlatformStableCount => Vec::new(),
        }
    }
}

fn operand(names: &[&str], role: Role) -> LnsConfigConstraintOperand {
    LnsConfigConstraintOperand::new(
        LnsConfigPath::new(names.iter().map(|name| Segment::field(*name))),
        role,
    )
}

fn variant_operand(
    owner: &[&str],
    variant: &str,
    field: &str,
    role: Role,
) -> LnsConfigConstraintOperand {
    let mut segments = owner
        .iter()
        .map(|name| Segment::field(*name))
        .collect::<Vec<_>>();
    segments.push(Segment::variant(variant));
    segments.push(Segment::field(field));
    LnsConfigConstraintOperand::new(LnsConfigPath::new(segments), role)
}

fn segmented_operand(field: &str, role: Role) -> LnsConfigConstraintOperand {
    LnsConfigConstraintOperand::new(
        LnsConfigPath::new([
            Segment::field("neighborhood"),
            Segment::field("operator_selection"),
            Segment::variant("segmented-roulette"),
            Segment::field("config"),
            Segment::field(field),
        ]),
        role,
    )
}

fn schedule_operand(root: &str, field: &str, role: Role) -> LnsConfigConstraintOperand {
    LnsConfigConstraintOperand::new(
        LnsConfigPath::new([
            Segment::field(root),
            Segment::field("entries"),
            Segment::collection_entry_template(),
            Segment::field(field),
        ]),
        role,
    )
}

fn schedule_root_operand(root: &str, role: Role) -> LnsConfigConstraintOperand {
    LnsConfigConstraintOperand::new(
        LnsConfigPath::new([Segment::field(root), Segment::field("entries")]),
        role,
    )
}

fn schedule_operands(enabled_positive: bool) -> Vec<LnsConfigConstraintOperand> {
    [
        ("pre_lns_operators", "max_drafts_per_visit"),
        ("proposal_refiners", "max_outputs_per_input"),
    ]
    .into_iter()
    .flat_map(|(root, output)| {
        let mut operands = vec![
            schedule_operand(root, "enabled", Role::EnablingField),
            schedule_operand(root, output, Role::RetainedOutput),
        ];
        if !enabled_positive {
            operands.push(schedule_operand(
                root,
                "max_draft_attempts_per_invocation",
                Role::DraftAttempts,
            ));
        }
        operands
    })
    .collect()
}

/// Returns the canonical descriptor registry consumed by static discovery.
#[expect(
    clippy::redundant_pub_crate,
    reason = "the parent rules module re-exports descriptors to sibling discovery projections"
)]
pub(crate) fn constraint_descriptors() -> Vec<LnsConfigConstraintDescriptor> {
    LnsConfigRule::ALL
        .iter()
        .copied()
        .map(LnsConfigRule::descriptor)
        .collect()
}

pub(super) fn canonical_constraint_descriptor(
    id: &LnsConfigConstraintId,
) -> Option<LnsConfigConstraintDescriptor> {
    let mut descriptor = LnsConfigRule::ALL
        .iter()
        .copied()
        .find(|rule| rule.id() == *id)?
        .descriptor();
    descriptor.operands.sort();
    Some(descriptor)
}
