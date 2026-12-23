// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact cross-field constraint and projected-schema contracts.

#![expect(
    clippy::expect_used,
    reason = "contract fixtures fail loudly at exact schema boundaries"
)]

use std::collections::{BTreeMap, BTreeSet};

use constraint_solver_core::{
    LnsConfigConstraintId, LnsConfigConstraintOperandRole as Role,
    LnsConfigConstraintOperandScope as Scope, LnsConfigPath, LnsConfigPathSegment as Segment,
    LnsConfigSchema, LnsSearchConfig,
};

type Operand = (LnsConfigPath, Role);

fn fields(names: &[&str]) -> LnsConfigPath {
    LnsConfigPath::new(names.iter().map(|name| Segment::field(*name)))
}

fn variant(owner: &[&str], variant: &str, field: &str) -> LnsConfigPath {
    LnsConfigPath::new(
        owner
            .iter()
            .map(|name| Segment::field(*name))
            .chain([Segment::variant(variant), Segment::field(field)]),
    )
}

fn segmented(field: &str) -> LnsConfigPath {
    LnsConfigPath::new([
        Segment::field("neighborhood"),
        Segment::field("operator_selection"),
        Segment::variant("segmented-roulette"),
        Segment::field("config"),
        Segment::field(field),
    ])
}

fn schedule(root: &str, field: &str) -> LnsConfigPath {
    LnsConfigPath::new([
        Segment::field(root),
        Segment::field("entries"),
        Segment::collection_entry_template(),
        Segment::field(field),
    ])
}

fn entry(
    id: &str,
    operands: impl IntoIterator<Item = Operand>,
) -> (LnsConfigConstraintId, BTreeSet<Operand>) {
    (
        LnsConfigConstraintId::new(id),
        operands.into_iter().collect(),
    )
}

fn expected_cross_field_operands() -> BTreeMap<LnsConfigConstraintId, BTreeSet<Operand>> {
    [
        entry(
            "lns-config/archive-restart-requires-capacity",
            [
                (fields(&["restart", "archive", "capacity"]), Role::Capacity),
                (
                    fields(&[
                        "restart",
                        "archive",
                        "restart_after_non_improving_iterations",
                    ]),
                    Role::Trigger,
                ),
            ],
        ),
        entry(
            "lns-config/minimum-weight-at-most-initial",
            [
                (segmented("minimum_weight"), Role::Minimum),
                (segmented("initial_weight"), Role::Maximum),
            ],
        ),
        entry(
            "lns-config/draft-attempts-cover-outputs",
            schedule_family_operands(true),
        ),
        entry(
            "lns-config/enabled-output-positive",
            schedule_family_operands(false),
        ),
        entry(
            "lns-config/refinement-multiplicity-fits-u64",
            [
                (fields(&["proposal_refiners", "entries"]), Role::Schedule),
                (
                    schedule("proposal_refiners", "enabled"),
                    Role::EnablingField,
                ),
                (
                    schedule("proposal_refiners", "max_outputs_per_input"),
                    Role::RetainedOutput,
                ),
            ],
        ),
        entry(
            "lns-config/checkpoint-truncation",
            [
                (
                    variant(
                        &["termination", "limit"],
                        "deterministic-iterations",
                        "max_iterations",
                    ),
                    Role::RunHorizon,
                ),
                (
                    fields(&["checkpoint", "completed_iterations"]),
                    Role::Checkpoint,
                ),
            ],
        ),
    ]
    .into_iter()
    .collect()
}

fn schedule_family_operands(include_attempts: bool) -> Vec<Operand> {
    [
        ("pre_lns_operators", "max_drafts_per_visit"),
        ("proposal_refiners", "max_outputs_per_input"),
    ]
    .into_iter()
    .flat_map(|(root, output)| {
        let mut operands = vec![
            (schedule(root, "enabled"), Role::EnablingField),
            (schedule(root, output), Role::RetainedOutput),
        ];
        if include_attempts {
            operands.push((
                schedule(root, "max_draft_attempts_per_invocation"),
                Role::DraftAttempts,
            ));
        }
        operands
    })
    .collect()
}

#[test]
fn cross_field_operands_match_the_independent_exact_contract() {
    let schema = LnsSearchConfig::discovery_schema().expect("schema");
    let actual = schema
        .constraints()
        .iter()
        .filter(|descriptor| !descriptor.operands.is_empty())
        .map(|descriptor| {
            (
                descriptor.id.clone(),
                descriptor
                    .operands
                    .iter()
                    .map(|operand| (operand.path.clone(), operand.role))
                    .collect::<BTreeSet<_>>(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(actual, expected_cross_field_operands());

    for descriptor in schema.constraints() {
        for operand in &descriptor.operands {
            assert_eq!(operand.scope, Scope::IncludedTemplate);
            let template = schema
                .fields()
                .iter()
                .find(|field| field.path == operand.path)
                .expect("full-schema operand names an exact template");
            assert!(template.constraint_ids.contains(&descriptor.id));
        }
    }
}

#[test]
fn strict_prefix_projection_marks_omitted_operands_external() {
    let schema = LnsSearchConfig::discovery_schema().expect("schema");
    let prefix = fields(&["pre_lns_operators"]);
    let filtered = schema.filter_path_prefix(&prefix);
    assert_ne!(filtered.fields(), []);
    assert!(filtered.fields().len() < schema.fields().len());

    let filtered_paths = filtered
        .fields()
        .iter()
        .map(|field| field.path.clone())
        .collect::<BTreeSet<_>>();
    let full_paths = schema
        .fields()
        .iter()
        .map(|field| field.path.clone())
        .collect::<BTreeSet<_>>();
    let mut observed_external = false;
    for descriptor in filtered.constraints() {
        let original = schema
            .constraints()
            .iter()
            .find(|candidate| candidate.id == descriptor.id)
            .expect("projected descriptor comes from full schema");
        assert_eq!(
            descriptor
                .operands
                .iter()
                .map(|operand| (&operand.path, operand.role))
                .collect::<BTreeSet<_>>(),
            original
                .operands
                .iter()
                .map(|operand| (&operand.path, operand.role))
                .collect::<BTreeSet<_>>()
        );
        for operand in &descriptor.operands {
            let included = filtered_paths.contains(&operand.path);
            assert_eq!(
                operand.scope,
                if included {
                    Scope::IncludedTemplate
                } else {
                    Scope::ExternalTemplate
                }
            );
            assert!(full_paths.contains(&operand.path));
            observed_external |= !included;
        }
    }
    assert!(observed_external);
    assert_checked_round_trip(&filtered);

    let downstream = fields(&["repair", "search"]);
    let mounted = filtered.with_path_prefix(&downstream);
    for (before, after) in filtered.fields().iter().zip(mounted.fields()) {
        assert_eq!(
            after.path.strip_prefix(&downstream),
            Some(before.path.clone())
        );
    }
    for (before, after) in filtered.constraints().iter().zip(mounted.constraints()) {
        for (before_operand, after_operand) in before.operands.iter().zip(&after.operands) {
            assert_eq!(
                after_operand.path.strip_prefix(&downstream),
                Some(before_operand.path.clone())
            );
            assert_eq!(after_operand.scope, before_operand.scope);
        }
    }
}

fn assert_checked_round_trip(schema: &LnsConfigSchema) {
    let bytes = schema.canonical_json().expect("projection serializes");
    assert_eq!(
        serde_json::from_slice::<LnsConfigSchema>(&bytes).expect("projection decodes checked"),
        *schema,
        "checked round trip must preserve the exact schema projection"
    );
}
