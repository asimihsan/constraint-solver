// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::{
    LnsConfigComparator as Comparator, LnsConfigComparisonReference as Reference,
    LnsConfigFieldSemantics, LnsConfigSchemaKind as Kind, LnsConfigValue as Value,
    LnsConfigZeroSemantics as Zero,
};
use crate::{
    UcbConfig,
    lns::config::rules::{
        LNS_CONFIG_UCB_COEFFICIENT_PPM_MAX, LNS_CONFIG_UCB_COLD_START_MIN_PULLS_MAX,
        LNS_CONFIG_UCB_DECAY_HALF_LIFE_DECISIONS_MAX, LNS_CONFIG_UCB_EPSILON_FLOOR_PER_MILLE_MAX,
        LnsConfigRule as Rule,
    },
};

#[derive(Clone, Copy)]
pub(super) enum UcbField {
    CoefficientPpm,
    ColdStartMinPulls,
    DecayHalfLifeDecisions,
    EpsilonFloorPerMille,
}

impl UcbField {
    pub(super) const ALL: [Self; 4] = [
        Self::CoefficientPpm,
        Self::ColdStartMinPulls,
        Self::DecayHalfLifeDecisions,
        Self::EpsilonFloorPerMille,
    ];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::CoefficientPpm => "coefficient_ppm",
            Self::ColdStartMinPulls => "cold_start_min_pulls",
            Self::DecayHalfLifeDecisions => "decay_half_life_decisions",
            Self::EpsilonFloorPerMille => "epsilon_floor_per_mille",
        }
    }

    /// Declared value shape. The two v2 knobs are optional in the canonical
    /// serialization (their disabled defaults are skipped, keeping the
    /// pre-v2 canonical bytes identical), so their schema kind is optional.
    pub(super) fn schema_kind(self) -> Kind {
        match self {
            Self::CoefficientPpm => Kind::UnsignedScalar {
                inclusive_minimum: Some(0),
                inclusive_maximum: Some(LNS_CONFIG_UCB_COEFFICIENT_PPM_MAX),
            },
            Self::ColdStartMinPulls => Kind::UnsignedScalar {
                inclusive_minimum: Some(1),
                inclusive_maximum: Some(LNS_CONFIG_UCB_COLD_START_MIN_PULLS_MAX),
            },
            Self::DecayHalfLifeDecisions => Kind::Optional {
                value_kind: Box::new(Kind::UnsignedScalar {
                    inclusive_minimum: Some(1),
                    inclusive_maximum: Some(LNS_CONFIG_UCB_DECAY_HALF_LIFE_DECISIONS_MAX),
                }),
            },
            Self::EpsilonFloorPerMille => Kind::Optional {
                value_kind: Box::new(Kind::UnsignedScalar {
                    inclusive_minimum: Some(1),
                    inclusive_maximum: Some(LNS_CONFIG_UCB_EPSILON_FLOOR_PER_MILLE_MAX),
                }),
            },
        }
    }

    /// Documented default under the robust default configuration.
    pub(super) fn documented_default(self, defaults: UcbConfig) -> Value {
        self.configured_value(defaults)
            .unwrap_or(Value::Optional(None))
    }

    /// Configured occurrence value; `None` when the knob is disabled and its
    /// leaf is absent from the canonical serialization.
    pub(super) fn configured_value(self, config: UcbConfig) -> Option<Value> {
        match self {
            Self::CoefficientPpm => Some(Value::UnsignedScalar(config.coefficient_ppm)),
            Self::ColdStartMinPulls => {
                Some(Value::UnsignedScalar(config.cold_start_min_pulls.get()))
            }
            Self::DecayHalfLifeDecisions => config.decay_half_life_decisions.map(|half_life| {
                Value::Optional(Some(Box::new(Value::UnsignedScalar(half_life.get()))))
            }),
            Self::EpsilonFloorPerMille => (config.epsilon_floor_per_mille > 0).then(|| {
                Value::Optional(Some(Box::new(Value::UnsignedScalar(
                    config.epsilon_floor_per_mille,
                ))))
            }),
        }
    }

    pub(super) const fn semantics(self) -> LnsConfigFieldSemantics {
        match self {
            // Zero disables exploration (pure exploitation), which is valid.
            // The optional v2 knobs are disabled by absence; a present value
            // is never zero, so zero is marked a legal (disabled) value.
            Self::CoefficientPpm | Self::DecayHalfLifeDecisions | Self::EpsilonFloorPerMille => {
                LnsConfigFieldSemantics {
                    unit: None,
                    counted_event: None,
                    reset_scope: None,
                    inclusive: true,
                    zero: Zero::Value,
                    comparator: Comparator::None,
                    comparison_reference: Reference::None,
                }
            }
            // Zero is unrepresentable: scoring a never-pulled arm is a typed
            // arithmetic error, so at least one forced pull is required.
            Self::ColdStartMinPulls => LnsConfigFieldSemantics {
                unit: None,
                counted_event: None,
                reset_scope: None,
                inclusive: true,
                zero: Zero::Invalid,
                comparator: Comparator::None,
                comparison_reference: Reference::None,
            },
        }
    }

    pub(super) fn constraints(self) -> Vec<super::LnsConfigConstraintId> {
        let rules = match self {
            Self::CoefficientPpm
            | Self::ColdStartMinPulls
            | Self::DecayHalfLifeDecisions
            | Self::EpsilonFloorPerMille => [Rule::ScalarInclusiveRange, Rule::VariantActivation],
        };
        rules.iter().map(|rule| rule.id()).collect()
    }
}
