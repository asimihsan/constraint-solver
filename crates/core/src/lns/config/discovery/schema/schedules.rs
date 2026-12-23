// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::super::{
    LnsConfigActivationCondition as Activation, LnsConfigCountedEvent as Event,
    LnsConfigFieldSchema, LnsConfigFieldSemantics, LnsConfigPath, LnsConfigPathSegment as Segment,
    LnsConfigSchemaKind as Kind, LnsConfigValue as Value, LnsConfigZeroSemantics as Zero,
};
use crate::{LnsConfigUnit, lns::config::rules::LnsConfigRule as Rule};

use super::super::schedule::ScheduleFamily;
use super::support::{closed, field, ids, path, plain, structured_kind, unsigned, work_with_reset};

pub(super) fn schedule_fields() -> Vec<LnsConfigFieldSchema> {
    ScheduleFamily::ALL
        .into_iter()
        .flat_map(schedule_family)
        .collect()
}

fn schedule_family(family: ScheduleFamily) -> Vec<LnsConfigFieldSchema> {
    let root = family.root();
    let entries_path = path(&[root, "entries"]);
    let active = Activation::CollectionEntryPresent {
        path: entries_path.clone(),
    };
    let leaf = |payload: &[&str], kind: Kind, semantics: LnsConfigFieldSemantics| {
        let mut segments = entries_path.segments().to_vec();
        segments.push(Segment::collection_entry_template());
        segments.extend(payload.iter().map(|name| Segment::field(*name)));
        LnsConfigFieldSchema::new(
            LnsConfigPath::new(segments),
            kind,
            semantics,
            active.clone(),
        )
    };
    let mut fields = vec![
        field(
            &[root, "entries"],
            Kind::OrderedCollection {
                entry_kind: Box::new(Kind::StableIdScheduleEntry {
                    value_kind: Box::new(structured_kind(family.entry_type_id())),
                }),
            },
            plain(Zero::Disables),
        )
        .with_documented_default(Value::OrderedCollection(Vec::new())),
        leaf(
            &["operator_id"],
            structured_kind("lns-operator-id/v1"),
            plain(Zero::Invalid),
        )
        .with_constraint_ids(ids(&[Rule::StableIdNonEmpty, Rule::StableIdUnique])),
        leaf(&["enabled"], Kind::Boolean, plain(Zero::Value)).with_constraint_ids(ids(&[
            Rule::EnabledOutputPositive,
            Rule::DraftAttemptsCoverOutputs,
        ])),
        leaf(
            &[family.retained_field()],
            unsigned(Some(0), None),
            work_with_reset(
                LnsConfigUnit::Count,
                Event::RetainedRecord,
                Zero::Disables,
                family.counter_reset_scope(),
            ),
        )
        .with_constraint_ids(ids(&[
            Rule::ScalarInclusiveRange,
            Rule::EnabledOutputPositive,
            Rule::DraftAttemptsCoverOutputs,
        ])),
        leaf(
            &["max_draft_attempts_per_invocation"],
            unsigned(Some(0), None),
            work_with_reset(
                LnsConfigUnit::DraftAttempts,
                Event::DraftAttempt,
                Zero::Disables,
                family.counter_reset_scope(),
            ),
        )
        .with_constraint_ids(ids(&[Rule::DraftAttemptsCoverOutputs])),
        leaf(
            &["draft_attempt_reset_scope"],
            closed(&[family.reset_scope()]),
            plain(Zero::Value),
        ),
    ];
    for outcome in ["unsupported", "work_exhausted", "failed"] {
        fields.push(leaf(
            &["outcomes", outcome],
            closed(family.outcomes()),
            plain(Zero::Value),
        ));
    }
    if let Some(constraint) = family.multiplicity_constraint() {
        for template in &mut fields {
            if template.path == entries_path
                || template.path.segments().last() == Some(&Segment::field("enabled"))
                || template.path.segments().last() == Some(&Segment::field(family.retained_field()))
            {
                template.constraint_ids.push(constraint.id());
            }
        }
    }
    fields
}
