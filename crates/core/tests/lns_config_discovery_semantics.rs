// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact static activation and semantic-axis contracts.

#![expect(
    clippy::min_ident_chars,
    reason = "p and v are compact typed-path constructors used throughout this contract table"
)]

use std::collections::BTreeMap;

use constraint_solver_core::{
    LnsConfigActivationCondition as Activation, LnsConfigComparator as Comparator,
    LnsConfigComparisonReference as Reference, LnsConfigCountedEvent as Event, LnsConfigPath,
    LnsConfigPathSegment as Segment, LnsConfigResetScope as Reset, LnsConfigUnit as Unit,
    LnsConfigZeroSemantics as Zero, LnsSearchConfig,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Meta {
    unit: Option<Unit>,
    event: Option<Event>,
    reset: Option<Reset>,
    zero: Zero,
    comparator: Comparator,
    reference: Reference,
}

impl Meta {
    const fn work(unit: Unit, event: Event, reset: Reset, zero: Zero) -> Self {
        Self {
            unit: Some(unit),
            event: Some(event),
            reset: Some(reset),
            zero,
            comparator: Comparator::None,
            reference: Reference::None,
        }
    }

    const fn zero(zero: Zero) -> Self {
        Self {
            unit: None,
            event: None,
            reset: None,
            zero,
            comparator: Comparator::None,
            reference: Reference::None,
        }
    }

    const fn comparison(comparator: Comparator, reference: Reference) -> Self {
        Self {
            unit: None,
            event: None,
            reset: None,
            zero: Zero::Value,
            comparator,
            reference,
        }
    }

    const fn is_non_neutral(self) -> bool {
        self.unit.is_some()
            || self.event.is_some()
            || self.reset.is_some()
            || !matches!(self.zero, Zero::Value)
            || !matches!(self.comparator, Comparator::None)
            || !matches!(self.reference, Reference::None)
    }
}

fn p(names: &[&str]) -> LnsConfigPath {
    LnsConfigPath::new(names.iter().map(|name| Segment::field(*name)))
}

fn v(owner: &[&str], variant: &str, payload: &[&str]) -> LnsConfigPath {
    LnsConfigPath::new(
        owner
            .iter()
            .map(|name| Segment::field(*name))
            .chain([Segment::variant(variant)])
            .chain(payload.iter().map(|name| Segment::field(*name))),
    )
}

fn entry(root: &str, payload: &[&str]) -> LnsConfigPath {
    LnsConfigPath::new(
        [
            Segment::field(root),
            Segment::field("entries"),
            Segment::collection_entry_template(),
        ]
        .into_iter()
        .chain(payload.iter().map(|name| Segment::field(*name))),
    )
}

fn threshold_level() -> LnsConfigPath {
    LnsConfigPath::new([
        Segment::field("neighborhood"),
        Segment::field("phase_exploration"),
        Segment::field("acceptance_thresholds"),
        Segment::score_level_template(),
    ])
}

#[test]
fn non_neutral_semantic_axes_match_the_independent_exact_contract() {
    let schema = LnsSearchConfig::discovery_schema().expect("schema");
    assert!(
        schema
            .fields()
            .iter()
            .all(|field| field.semantics.inclusive)
    );
    let actual = schema
        .fields()
        .iter()
        .filter_map(|field| {
            let semantics = Meta {
                unit: field.semantics.unit,
                event: field.semantics.counted_event,
                reset: field.semantics.reset_scope,
                zero: field.semantics.zero,
                comparator: field.semantics.comparator,
                reference: field.semantics.comparison_reference,
            };
            semantics
                .is_non_neutral()
                .then(|| (field.path.clone(), semantics))
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(actual, expected_semantics());
}

fn expected_semantics() -> BTreeMap<LnsConfigPath, Meta> {
    let run = Reset::PerRun;
    let mut expected = BTreeMap::new();
    insert(
        &mut expected,
        &[p(&["checkpoint", "completed_iterations"])],
        Meta::work(
            Unit::CompletedIterations,
            Event::CompletedIteration,
            run,
            Zero::Value,
        ),
    );
    insert(
        &mut expected,
        &[p(&["evidence", "max_final_violations"])],
        Meta::work(Unit::Count, Event::RetainedRecord, run, Zero::Disables),
    );
    insert(
        &mut expected,
        &[p(&["evidence", "max_referenced_payload_bytes_per_visit"])],
        Meta::work(Unit::Bytes, Event::RetainedRecord, run, Zero::Value),
    );
    insert(
        &mut expected,
        &[p(&["evidence", "max_referenced_subjects_per_visit"])],
        Meta::work(Unit::Count, Event::RetainedRecord, run, Zero::Value),
    );
    insert(
        &mut expected,
        &[p(&["pre_lns_operators", "max_retained_snapshot_bytes"])],
        Meta::work(Unit::Bytes, Event::RetainedRecord, run, Zero::Disables),
    );
    insert(
        &mut expected,
        &[p(&["memory", "initial_tabu_keys"])],
        Meta::zero(Zero::Disables),
    );
    insert(
        &mut expected,
        &[p(&["memory", "repeat_window"])],
        Meta::work(Unit::Count, Event::AppliedStep, run, Zero::Disables),
    );
    insert(
        &mut expected,
        &[p(&["memory", "tabu_tenure"])],
        Meta::work(
            Unit::CompletedIterations,
            Event::CompletedIteration,
            run,
            Zero::Disables,
        ),
    );
    segmented_semantics(&mut expected);
    exploration_semantics(&mut expected);
    schedule_semantics(
        &mut expected,
        "pre_lns_operators",
        "max_drafts_per_visit",
        Reset::PerNamedVisit,
    );
    schedule_semantics(
        &mut expected,
        "proposal_refiners",
        "max_outputs_per_input",
        Reset::PerNamedInput,
    );
    archive_and_termination_semantics(&mut expected);
    expected
}

fn segmented_semantics(expected: &mut BTreeMap<LnsConfigPath, Meta>) {
    insert(
        expected,
        &[
            v(
                &["neighborhood", "operator_selection"],
                "segmented-roulette",
                &["config", "initial_weight"],
            ),
            v(
                &["neighborhood", "operator_selection"],
                "segmented-roulette",
                &["config", "minimum_weight"],
            ),
        ],
        Meta::zero(Zero::Invalid),
    );
    insert(
        expected,
        &[v(
            &["neighborhood", "operator_selection"],
            "segmented-roulette",
            &["config", "segment_length"],
        )],
        Meta::work(
            Unit::CompletedIterations,
            Event::CompletedIteration,
            Reset::PerRun,
            Zero::Invalid,
        ),
    );
    insert(
        expected,
        &[
            v(
                &["neighborhood", "operator_selection"],
                "ucb",
                &["config", "cold_start_min_pulls"],
            ),
            v(
                &["neighborhood", "operator_selection"],
                "dirichlet-ts",
                &["config", "cold_start_min_pulls"],
            ),
        ],
        Meta::zero(Zero::Invalid),
    );
}

fn exploration_semantics(expected: &mut BTreeMap<LnsConfigPath, Meta>) {
    let run = Reset::PerRun;
    insert(
        expected,
        &[
            p(&["neighborhood", "phase_exploration", "acceptance_thresholds"]),
            threshold_level(),
        ],
        Meta::comparison(Comparator::ComponentwiseDeterioration, Reference::Current),
    );
    insert(
        expected,
        &[p(&[
            "neighborhood",
            "phase_exploration",
            "max_sequence_depth",
        ])],
        Meta::work(Unit::Count, Event::AppliedStep, run, Zero::Invalid),
    );
    insert(
        expected,
        &[p(&[
            "neighborhood",
            "phase_exploration",
            "operator_repeat_attempts",
        ])],
        Meta::work(Unit::Count, Event::Proposal, run, Zero::Invalid),
    );
    insert(
        expected,
        &[
            p(&["neighborhood", "phase_exploration", "restart_iterations"]),
            p(&["neighborhood", "phase_exploration", "startup_iterations"]),
        ],
        Meta::work(
            Unit::CompletedIterations,
            Event::ExplorationProbe,
            run,
            Zero::Disables,
        ),
    );
}

fn schedule_semantics(
    expected: &mut BTreeMap<LnsConfigPath, Meta>,
    root: &str,
    output: &str,
    reset: Reset,
) {
    insert(
        expected,
        &[p(&[root, "entries"])],
        Meta::zero(Zero::Disables),
    );
    insert(
        expected,
        &[entry(root, &["operator_id"])],
        Meta::zero(Zero::Invalid),
    );
    insert(
        expected,
        &[entry(root, &[output])],
        Meta::work(Unit::Count, Event::RetainedRecord, reset, Zero::Disables),
    );
    insert(
        expected,
        &[entry(root, &["max_draft_attempts_per_invocation"])],
        Meta::work(
            Unit::DraftAttempts,
            Event::DraftAttempt,
            reset,
            Zero::Disables,
        ),
    );
}

fn archive_and_termination_semantics(expected: &mut BTreeMap<LnsConfigPath, Meta>) {
    let run = Reset::PerRun;
    insert(
        expected,
        &[p(&["restart", "archive", "capacity"])],
        Meta::work(Unit::Count, Event::RetainedRecord, run, Zero::Disables),
    );
    insert(
        expected,
        &[p(&[
            "restart",
            "archive",
            "restart_after_non_improving_iterations",
        ])],
        Meta::work(
            Unit::CompletedIterations,
            Event::CompletedIteration,
            run,
            Zero::Disables,
        ),
    );
    insert(
        expected,
        &[
            p(&["restart", "archive", "insertion_policy"]),
            p(&["restart", "archive", "selection_policy"]),
            p(&["trajectory", "final_state_policy"]),
        ],
        Meta::comparison(Comparator::LexicographicScore, Reference::BestSoFar),
    );
    insert(
        expected,
        &[p(&["schema_version"])],
        Meta::zero(Zero::Invalid),
    );
    insert(
        expected,
        &[v(
            &["termination", "limit"],
            "deterministic-iterations",
            &["max_iterations"],
        )],
        Meta::work(
            Unit::CompletedIterations,
            Event::CompletedIteration,
            run,
            Zero::Value,
        ),
    );
    insert(
        expected,
        &[v(
            &["termination", "limit"],
            "preview-wall-clock",
            &["max_milliseconds"],
        )],
        Meta::work(
            Unit::WallClockMilliseconds,
            Event::WallClockMillisecond,
            run,
            Zero::Invalid,
        ),
    );
    insert(
        expected,
        &[p(&["termination", "target_score"])],
        Meta::comparison(
            Comparator::LexicographicScore,
            Reference::ConfiguredThreshold,
        ),
    );
    insert(
        expected,
        &[p(&["trajectory", "acceptance"])],
        Meta::comparison(Comparator::LexicographicScore, Reference::Current),
    );
    insert(
        expected,
        &[v(&["trajectory", "acceptance"], "Late", &["history_len"])],
        Meta::work(Unit::Count, Event::AppliedStep, run, Zero::Invalid),
    );
}

fn insert(map: &mut BTreeMap<LnsConfigPath, Meta>, paths: &[LnsConfigPath], semantics: Meta) {
    for path in paths {
        assert!(
            map.insert(path.clone(), semantics).is_none(),
            "duplicate expected path {path:?}"
        );
    }
}

#[test]
fn non_always_activation_metadata_matches_the_independent_exact_contract() {
    let schema = LnsSearchConfig::discovery_schema().expect("schema");
    let actual = schema
        .fields()
        .iter()
        .filter(|field| !matches!(field.activation, Activation::Always))
        .map(|field| (field.path.clone(), field.activation.clone()))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(actual, expected_activations());
}

#[path = "support/lns_config_discovery_activations.rs"]
mod activations_expected;
use activations_expected::expected_activations;
