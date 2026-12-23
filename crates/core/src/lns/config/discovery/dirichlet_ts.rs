// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::{
    LnsConfigComparator as Comparator, LnsConfigComparisonReference as Reference,
    LnsConfigFieldSemantics, LnsConfigSchemaKind as Kind, LnsConfigStructuredTypeId,
    LnsConfigValue as Value, LnsConfigZeroSemantics as Zero,
};
use crate::{
    DirichletTsConfig,
    lns::config::rules::{
        LNS_CONFIG_DIRICHLET_TS_COLD_START_MIN_PULLS_MAX,
        LNS_CONFIG_DIRICHLET_TS_DECAY_HALF_LIFE_DECISIONS_MAX, LnsConfigRule as Rule,
    },
};

/// Stable external type identity for an authored per-class prior.
pub(super) const DIRICHLET_PRIOR_TABLE_TYPE_ID: &str = "dirichlet-prior-table/v1";

// A completeness guard for this enum lives in the discovery-matrix fixture
// rather than here: see `lns_config_discovery_fixture::fixture_completeness`.
// Guarding at the fixture is strictly stronger, because it forces a new field to
// be SET, which makes the generic serde-leaf oracle compare it against this
// enum and fail when a variant is missing. A guard here could only force someone
// to look at this file, not to publish the field.

#[derive(Clone, Copy)]
pub(super) enum DirichletTsField {
    ColdStartMinPulls,
    DecayHalfLifeDecisions,
    ClassPriors,
}

impl DirichletTsField {
    pub(super) const ALL: [Self; 3] = [
        Self::ColdStartMinPulls,
        Self::DecayHalfLifeDecisions,
        Self::ClassPriors,
    ];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::ColdStartMinPulls => "cold_start_min_pulls",
            Self::DecayHalfLifeDecisions => "decay_half_life_decisions",
            Self::ClassPriors => "class_priors",
        }
    }

    /// Declared value shape. The decay half-life is optional in the canonical
    /// serialization (its disabled default is skipped, keeping decay-off bytes
    /// identical), so its schema kind is optional.
    pub(super) fn schema_kind(self) -> Kind {
        match self {
            Self::ColdStartMinPulls => Kind::UnsignedScalar {
                inclusive_minimum: Some(1),
                inclusive_maximum: Some(LNS_CONFIG_DIRICHLET_TS_COLD_START_MIN_PULLS_MAX),
            },
            Self::DecayHalfLifeDecisions => Kind::Optional {
                value_kind: Box::new(Kind::UnsignedScalar {
                    inclusive_minimum: Some(1),
                    inclusive_maximum: Some(LNS_CONFIG_DIRICHLET_TS_DECAY_HALF_LIFE_DECISIONS_MAX),
                }),
            },
            // A prior table is a per-family map of nine milli-count leaves
            // under one external contract, not a scalar, so it publishes as a
            // typed structured value. Absent by default, which is what keeps
            // the default bit-identical.
            Self::ClassPriors => Kind::Optional {
                value_kind: Box::new(Kind::TypedStructured {
                    type_id: LnsConfigStructuredTypeId::new(DIRICHLET_PRIOR_TABLE_TYPE_ID),
                }),
            },
        }
    }

    /// Documented default under the robust default configuration.
    pub(super) fn documented_default(self, defaults: &DirichletTsConfig) -> Value {
        self.configured_value(defaults)
            .unwrap_or(Value::Optional(None))
    }

    /// Configured occurrence value; `None` when the knob is disabled and its
    /// leaf is absent from the canonical serialization.
    pub(super) fn configured_value(self, config: &DirichletTsConfig) -> Option<Value> {
        match self {
            Self::ColdStartMinPulls => {
                Some(Value::UnsignedScalar(config.cold_start_min_pulls.get()))
            }
            Self::DecayHalfLifeDecisions => config.decay_half_life_decisions.map(|half_life| {
                Value::Optional(Some(Box::new(Value::UnsignedScalar(half_life.get()))))
            }),
            Self::ClassPriors => config.class_priors.as_ref().map(|table| {
                Value::Optional(Some(Box::new(Value::TypedStructured {
                    type_id: LnsConfigStructuredTypeId::new(DIRICHLET_PRIOR_TABLE_TYPE_ID),
                    // The whole table is the contract: a per-family prior that
                    // published only its default would hide the very thing the
                    // table exists to express.
                    value: serde_json::json!(table),
                })))
            }),
        }
    }

    pub(super) const fn semantics(self) -> LnsConfigFieldSemantics {
        match self {
            // Zero is unrepresentable: an arm below the floor is force-pulled,
            // so at least one forced pull is required.
            Self::ColdStartMinPulls => LnsConfigFieldSemantics {
                unit: None,
                counted_event: None,
                reset_scope: None,
                inclusive: true,
                zero: Zero::Invalid,
                comparator: Comparator::None,
                comparison_reference: Reference::None,
            },
            // Both optional knobs are disabled by absence rather than by a
            // sentinel, and for both a present zero is legal and simply means
            // "asserts nothing" -- so zero is a value, not an invalid input.
            Self::DecayHalfLifeDecisions | Self::ClassPriors => LnsConfigFieldSemantics {
                unit: None,
                counted_event: None,
                reset_scope: None,
                inclusive: true,
                zero: Zero::Value,
                comparator: Comparator::None,
                comparison_reference: Reference::None,
            },
        }
    }

    pub(super) fn constraints(self) -> Vec<super::LnsConfigConstraintId> {
        let rules = match self {
            Self::ColdStartMinPulls | Self::DecayHalfLifeDecisions | Self::ClassPriors => {
                [Rule::ScalarInclusiveRange, Rule::VariantActivation]
            }
        };
        rules.iter().map(|rule| rule.id()).collect()
    }
}
