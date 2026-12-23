// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::super::{
    LnsConfigActivationCondition as Activation, LnsConfigComparator as Comparator,
    LnsConfigComparisonReference as Reference, LnsConfigCountedEvent as Event,
    LnsConfigFieldSchema, LnsConfigFieldSemantics, LnsConfigPath, LnsConfigPathSegment as Segment,
    LnsConfigSchemaKind as Kind, LnsConfigStructuredTypeId, LnsConfigValue as Value,
    LnsConfigZeroSemantics as Zero,
};
use crate::{LnsConfigResetScope, LnsConfigUnit, LnsFinalStatePolicy};

use super::super::super::rules::LnsConfigRule as Rule;

pub(super) fn field(
    path_names: &[&str],
    kind: Kind,
    semantics: LnsConfigFieldSemantics,
) -> LnsConfigFieldSchema {
    LnsConfigFieldSchema::new(path(path_names), kind, semantics, Activation::Always)
}

/// Authoring-schema fields for the `dirichlet-ts/v1` policy, each activated
/// only when that variant is selected.
pub(super) fn dirichlet_ts_fields() -> Vec<LnsConfigFieldSchema> {
    use super::super::dirichlet_ts::DirichletTsField;
    use crate::OperatorSelectionPolicyKind;

    let defaults = crate::DirichletTsConfig::robust_default();
    let selection_path = path(&["neighborhood", "operator_selection"]);
    let variant = OperatorSelectionPolicyKind::DirichletTs.label();
    let dirichlet_ts_active = variant_selected(&selection_path, variant);
    DirichletTsField::ALL
        .into_iter()
        .map(|descriptor| {
            variant_field(
                &["neighborhood", "operator_selection"],
                variant,
                &["config", descriptor.name()],
                descriptor.schema_kind(),
                descriptor.semantics(),
                dirichlet_ts_active.clone(),
            )
            .with_documented_default(descriptor.documented_default(&defaults))
            .with_constraint_ids(descriptor.constraints())
        })
        .collect()
}

pub(super) fn variant_field(
    owner: &[&str],
    variant: &str,
    payload: &[&str],
    kind: Kind,
    semantics: LnsConfigFieldSemantics,
    activation: Activation,
) -> LnsConfigFieldSchema {
    let mut segments = path(owner).segments().to_vec();
    segments.push(Segment::variant(variant));
    segments.extend(payload.iter().map(|name| Segment::field(*name)));
    LnsConfigFieldSchema::new(LnsConfigPath::new(segments), kind, semantics, activation)
}

pub(super) fn optional_score_level_field(
    owner: &[&str],
    kind: Kind,
    semantics: LnsConfigFieldSemantics,
) -> LnsConfigFieldSchema {
    let owner_path = path(owner);
    let mut segments = owner_path.segments().to_vec();
    segments.push(Segment::score_level_template());
    LnsConfigFieldSchema::new(
        LnsConfigPath::new(segments),
        kind,
        semantics,
        Activation::OptionalPresent { path: owner_path },
    )
}

pub(super) fn numeric_default(
    path_names: &[&str],
    default: u64,
    kind: Kind,
    semantics: LnsConfigFieldSemantics,
) -> LnsConfigFieldSchema {
    field(path_names, kind, semantics).with_documented_default(Value::UnsignedScalar(default))
}

#[expect(
    clippy::expect_used,
    reason = "Rust supports usize only on targets whose counts fit in the canonical u64 schema representation"
)]
pub(super) fn usize_default(value: usize) -> u64 {
    u64::try_from(value).expect("configuration count must fit in the canonical u64 representation")
}

pub(super) fn path(names: &[&str]) -> LnsConfigPath {
    super::super::common::field_path(names)
}

pub(super) const fn unsigned(minimum: Option<u64>, maximum: Option<u64>) -> Kind {
    Kind::UnsignedScalar {
        inclusive_minimum: minimum,
        inclusive_maximum: maximum,
    }
}

pub(super) fn closed(values: &[&str]) -> Kind {
    Kind::ClosedVariant {
        allowed_values: values.iter().map(|value| (*value).to_owned()).collect(),
    }
}

pub(super) fn structured_kind(type_id: &str) -> Kind {
    Kind::TypedStructured {
        type_id: LnsConfigStructuredTypeId::new(type_id),
    }
}

pub(super) const fn plain(zero: Zero) -> LnsConfigFieldSemantics {
    LnsConfigFieldSemantics {
        unit: None,
        counted_event: None,
        reset_scope: None,
        inclusive: true,
        zero,
        comparator: Comparator::None,
        comparison_reference: Reference::None,
    }
}

pub(super) const fn work(unit: LnsConfigUnit, event: Event, zero: Zero) -> LnsConfigFieldSemantics {
    work_with_reset(unit, event, zero, LnsConfigResetScope::PerRun)
}

pub(super) const fn work_with_reset(
    unit: LnsConfigUnit,
    event: Event,
    zero: Zero,
    reset_scope: LnsConfigResetScope,
) -> LnsConfigFieldSemantics {
    LnsConfigFieldSemantics {
        unit: Some(unit),
        counted_event: Some(event),
        reset_scope: Some(reset_scope),
        ..plain(zero)
    }
}

pub(super) const fn comparison(
    comparator: Comparator,
    reference: Reference,
) -> LnsConfigFieldSemantics {
    LnsConfigFieldSemantics {
        comparator,
        comparison_reference: reference,
        ..plain(Zero::Value)
    }
}

pub(super) fn variant_selected(owner: &LnsConfigPath, variant: &str) -> Activation {
    Activation::VariantSelected {
        path: owner.clone(),
        variant: variant.to_owned(),
    }
}

pub(super) fn ids(rules: &[Rule]) -> Vec<super::super::LnsConfigConstraintId> {
    rules.iter().map(|rule| rule.id()).collect()
}

pub(super) fn final_state_name(value: LnsFinalStatePolicy) -> String {
    value.label().into()
}
