// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::{
    LnsConfigComparator as Comparator, LnsConfigComparisonReference as Reference,
    LnsConfigCountedEvent as Event, LnsConfigFieldSemantics, LnsConfigZeroSemantics as Zero,
};
use crate::{
    LnsConfigResetScope, LnsConfigUnit, SegmentedRouletteConfig,
    lns::config::rules::{LNS_CONFIG_PER_MILLE_MAX, LnsConfigRule as Rule},
};

#[derive(Clone, Copy)]
pub(super) enum SegmentedField {
    SegmentLength,
    InitialWeight,
    MinimumWeight,
    DecayPerMille,
    MinimumProbabilityPerMille,
    QualityImportancePerMille,
    ReliabilityImportancePerMille,
}

impl SegmentedField {
    pub(super) const ALL: [Self; 7] = [
        Self::SegmentLength,
        Self::InitialWeight,
        Self::MinimumWeight,
        Self::DecayPerMille,
        Self::MinimumProbabilityPerMille,
        Self::QualityImportancePerMille,
        Self::ReliabilityImportancePerMille,
    ];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::SegmentLength => "segment_length",
            Self::InitialWeight => "initial_weight",
            Self::MinimumWeight => "minimum_weight",
            Self::DecayPerMille => "decay_per_mille",
            Self::MinimumProbabilityPerMille => "minimum_probability_per_mille",
            Self::QualityImportancePerMille => "quality_importance_per_mille",
            Self::ReliabilityImportancePerMille => "reliability_importance_per_mille",
        }
    }

    pub(super) const fn minimum(self) -> u64 {
        match self {
            Self::SegmentLength | Self::InitialWeight | Self::MinimumWeight => 1,
            Self::DecayPerMille
            | Self::MinimumProbabilityPerMille
            | Self::QualityImportancePerMille
            | Self::ReliabilityImportancePerMille => 0,
        }
    }

    pub(super) fn maximum(self) -> u64 {
        match self {
            Self::SegmentLength => u64::MAX,
            Self::InitialWeight | Self::MinimumWeight => u64::from(u32::MAX),
            Self::DecayPerMille
            | Self::MinimumProbabilityPerMille
            | Self::QualityImportancePerMille
            | Self::ReliabilityImportancePerMille => u64::from(LNS_CONFIG_PER_MILLE_MAX),
        }
    }

    pub(super) fn value(self, config: SegmentedRouletteConfig) -> u64 {
        match self {
            Self::SegmentLength => config.segment_length.get(),
            Self::InitialWeight => u64::from(core::num::NonZeroU64::from(config.initial_weight)),
            Self::MinimumWeight => u64::from(core::num::NonZeroU64::from(config.minimum_weight)),
            Self::DecayPerMille => u64::from(config.decay_per_mille),
            Self::MinimumProbabilityPerMille => u64::from(config.minimum_probability_per_mille),
            Self::QualityImportancePerMille => u64::from(config.quality_importance_per_mille),
            Self::ReliabilityImportancePerMille => {
                u64::from(config.reliability_importance_per_mille)
            }
        }
    }

    pub(super) const fn semantics(self) -> LnsConfigFieldSemantics {
        match self {
            Self::SegmentLength => LnsConfigFieldSemantics {
                unit: Some(LnsConfigUnit::CompletedIterations),
                counted_event: Some(Event::CompletedIteration),
                reset_scope: Some(LnsConfigResetScope::PerRun),
                inclusive: true,
                zero: Zero::Invalid,
                comparator: Comparator::None,
                comparison_reference: Reference::None,
            },
            Self::InitialWeight
            | Self::MinimumWeight
            | Self::DecayPerMille
            | Self::MinimumProbabilityPerMille
            | Self::QualityImportancePerMille
            | Self::ReliabilityImportancePerMille => LnsConfigFieldSemantics {
                unit: None,
                counted_event: None,
                reset_scope: None,
                inclusive: true,
                zero: if self.minimum() == 0 {
                    Zero::Value
                } else {
                    Zero::Invalid
                },
                comparator: Comparator::None,
                comparison_reference: Reference::None,
            },
        }
    }

    pub(super) fn constraints(self) -> Vec<super::LnsConfigConstraintId> {
        let rules = if matches!(self, Self::InitialWeight | Self::MinimumWeight) {
            &[
                Rule::ScalarInclusiveRange,
                Rule::VariantActivation,
                Rule::MinimumWeightAtMostInitial,
            ][..]
        } else {
            &[Rule::ScalarInclusiveRange, Rule::VariantActivation][..]
        };
        rules.iter().map(|rule| rule.id()).collect()
    }

    pub(super) const fn requires_runtime_context(self) -> bool {
        matches!(self, Self::SegmentLength)
    }
}
