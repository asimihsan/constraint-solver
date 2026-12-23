// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of the destroy-schedule configuration leaf.
//!
//! The reactive rule's cross-field invariant is enforced on every
//! construction path -- the serde parse boundary and the in-code
//! constructor share one check -- and the mapping to the runtime
//! schedule is pinned structurally to the hand-written solve call,
//! with a divergence control proving the schedule genuinely reacts.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use std::num::NonZeroU32;

use constraint_solver_lns::{
    AcceptancePolicy, ConflictedK, CspProblem, DestroySchedule, DestroySize, DeterministicRng,
    ReactiveDestroy, RetentionPolicy, RunSequence,
};
use constraint_solver_lns_config::{
    DestroyConfig, FreedConfig, InvalidDestroyConfig, ReactiveDestroyConfig, SearchConfig,
    solve_declared,
};
use proptest::prelude::{ProptestConfig, proptest};

mod support;
use support::{
    DirectSolveRequest, PHASE_WORK_TOML, nonzero_u64, nonzero_usize, phase_work_config,
    resolve_full, six_queens, solve_direct,
};

fn reactive_config(initial: usize, ceiling: usize, grow_after: u64) -> ReactiveDestroyConfig {
    ReactiveDestroyConfig::new(
        nonzero_usize(initial),
        nonzero_usize(ceiling),
        nonzero_u64(grow_after),
    )
    .expect("law fixtures use valid reactive rules")
}

fn nonzero_u32(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).expect("law inputs are non-zero")
}

fn fractional_config(numerator: u32, denominator: u32) -> DestroyConfig {
    DestroyConfig::Fraction {
        numerator: nonzero_u32(numerator),
        denominator: nonzero_u32(denominator),
    }
}

/// The one-authority law: the fractional config carries only the ratio, and
/// the count supplied by the problem boundary determines the runtime size for
/// every generated input. There is no serialized count that can disagree.
fn fractional_config_maps_to_kernel(numerator: u32, denominator: u32, elements: usize) {
    let configured = fractional_config(numerator, denominator)
        .to_schedule(elements)
        .expect("generated problem counts are non-zero")
        .next_size();
    let direct = DestroySchedule::fraction(
        nonzero_u32(numerator),
        nonzero_u32(denominator),
        nonzero_usize(elements),
    )
    .next_size();
    assert_eq!(
        configured, direct,
        "the config node must preserve all fractional schedule fields",
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn fractional_config_mapping_is_exact(
        numerator in 1_u32..=u32::MAX,
        denominator in 1_u32..=u32::MAX,
        elements in 1_usize..=usize::MAX,
    ) {
        fractional_config_maps_to_kernel(numerator, denominator, elements);
    }
}

#[test]
fn a_fractional_document_round_trips_to_the_builder_value() {
    let document = format!(
        "{}{}",
        "
budget_iterations = 200
freed = \"RandomK\"

[destroy.Fraction]
numerator = 1
denominator = 3
",
        PHASE_WORK_TOML
    );
    let parsed: SearchConfig = toml::from_str(&document).expect("the document is well-formed");
    let built = SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(fractional_config(1, 3))
        .freed(FreedConfig::RandomK)
        .phase_work(phase_work_config())
        .build();
    assert_eq!(parsed, built);

    let serialized = toml::to_string(&parsed).expect("a config always serializes");
    let reparsed: SearchConfig = toml::from_str(&serialized).expect("round-trip");
    assert_eq!(reparsed, parsed);
}

#[test]
fn invalid_fractional_documents_fail_the_parse() {
    for document in [
        "budget_iterations = 200\nfreed = \"RandomK\"\n\
         [destroy.Fraction]\nnumerator = 0\ndenominator = 3",
        "budget_iterations = 200\nfreed = \"RandomK\"\n\
         [destroy.Fraction]\nnumerator = 1\ndenominator = 0",
        "budget_iterations = 200\nfreed = \"RandomK\"\n\
         [destroy.Fraction]\nnumerator = 1\ndenominator = 3\nelements = 24",
        "budget_iterations = 200\nfreed = \"RandomK\"\n\
         [destroy.Fraction]\nnumerator = 1\ndenominator = 3\nextra = 1",
    ] {
        let complete_document = format!("{document}{PHASE_WORK_TOML}");
        toml::from_str::<SearchConfig>(&complete_document)
            .expect_err("an invalid fractional destroy document must fail the parse");
    }
}

#[test]
fn a_fractional_schedule_rejects_an_empty_problem_count() {
    let error = fractional_config(1, 3)
        .to_schedule(0)
        .expect_err("an empty problem cannot support a fractional destroy");
    assert_eq!(
        error,
        InvalidDestroyConfig::FractionOfEmptyProblem,
        "empty-problem rejection must stay typed",
    );
}

#[test]
fn configured_fractional_solve_rejects_an_empty_problem() {
    let config = SearchConfig::builder()
        .budget_iterations(nonzero_u64(1))
        .destroy(fractional_config(1, 3))
        .freed(FreedConfig::RandomK)
        .phase_work(phase_work_config())
        .build();
    let rng = DeterministicRng::new(0);
    let mut runs = RunSequence::new();
    let result = solve_declared()
        .config(config)
        .problem(CspProblem::<u8>::new())
        .rng(&rng)
        .runs(&mut runs)
        .call();
    let Err(error) = result else {
        panic!("the public solve boundary must reject an empty fractional problem");
    };

    assert_eq!(
        error,
        InvalidDestroyConfig::FractionOfEmptyProblem,
        "the public solve boundary must preserve the typed binding error",
    );
}

#[test]
fn the_fractional_mapping_replays_the_hand_written_call() {
    let config = SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(fractional_config(1, 3))
        .freed(FreedConfig::ConflictedK)
        .phase_work(phase_work_config())
        .build();
    let rng = DeterministicRng::new(2);
    let mut runs = RunSequence::new();

    let configured = solve_declared()
        .config(config.clone())
        .problem(six_queens())
        .rng(&rng)
        .runs(&mut runs)
        .maybe_retention(Some(RetentionPolicy::Full))
        .call()
        .expect("six queens has a non-zero variable count")
        .run_to_terminal();

    let direct_problem = six_queens();
    let resolved = resolve_full(&config, &direct_problem);
    let direct = solve_direct(DirectSolveRequest::new(
        resolved.clone(),
        direct_problem,
        ConflictedK,
        DestroySchedule::fraction(nonzero_u32(1), nonzero_u32(3), nonzero_usize(6)),
        AcceptancePolicy::greedy(),
        &rng,
    ));

    assert_eq!(
        configured.recorder().events(),
        direct.recorder().events(),
        "configured fractional runs must replay direct construction",
    );
    assert_eq!(
        configured.cause, direct.cause,
        "configured fractional runs must preserve the terminal cause",
    );
    assert_eq!(
        configured.rng, direct.rng,
        "configured fractional runs must preserve RNG evidence",
    );

    let smaller = solve_direct(DirectSolveRequest::new(
        resolved,
        six_queens(),
        ConflictedK,
        DestroySchedule::fraction(nonzero_u32(1), nonzero_u32(6), nonzero_usize(6)),
        AcceptancePolicy::greedy(),
        &rng,
    ));
    assert_ne!(
        configured.recorder().events(),
        smaller.recorder().events(),
        "the fixture must distinguish the configured fraction from a smaller one",
    );
}

/// The law: a reactive destroy document round-trips to the builder-built
/// value — both spellings of the schedule that grows on stalls.
#[test]
fn a_reactive_document_round_trips_to_the_builder_value() {
    let document = format!(
        "{}{}",
        "
budget_iterations = 200
freed = \"ConflictedK\"

[destroy.Reactive]
initial = 1
ceiling = 3
grow_after = 5
",
        PHASE_WORK_TOML
    );
    let parsed: SearchConfig = toml::from_str(&document).expect("the document is well-formed");
    let built = SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(DestroyConfig::Reactive(reactive_config(1, 3, 5)))
        .freed(FreedConfig::ConflictedK)
        .phase_work(phase_work_config())
        .build();
    assert_eq!(parsed, built);

    let serialized = toml::to_string(&parsed).expect("a config always serializes");
    let reparsed: SearchConfig = toml::from_str(&serialized).expect("round-trip");
    assert_eq!(reparsed, parsed);
}

/// The law: the destroy leaf validates at the parse boundary — a
/// reactive ceiling below the initial size, a zero at any of its
/// nonzero fields, and an unknown field inside the schedule each fail
/// the parse instead of reaching a run.
#[test]
fn invalid_destroy_documents_fail_the_parse() {
    for document in [
        // A ceiling that could never hold the starting size.
        "budget_iterations = 200\nfreed = \"RandomK\"\n\
         [destroy.Reactive]\ninitial = 3\nceiling = 2\ngrow_after = 5",
        // Zero magnitudes at each nonzero leaf.
        "budget_iterations = 200\nfreed = \"RandomK\"\n\
         [destroy.Reactive]\ninitial = 0\nceiling = 2\ngrow_after = 5",
        "budget_iterations = 200\nfreed = \"RandomK\"\n\
         [destroy.Reactive]\ninitial = 1\nceiling = 0\ngrow_after = 5",
        "budget_iterations = 200\nfreed = \"RandomK\"\n\
         [destroy.Reactive]\ninitial = 1\nceiling = 2\ngrow_after = 0",
        // A typo inside the schedule table.
        "budget_iterations = 200\nfreed = \"RandomK\"\n\
         [destroy.Fixed]\nsize = 2\ngrow_after = 5",
    ] {
        // On failure, expect_err prints the parsed config, identifying
        // which document wrongly parsed.
        let complete_document = format!("{document}{PHASE_WORK_TOML}");
        toml::from_str::<SearchConfig>(&complete_document)
            .expect_err("an invalid destroy document must fail the parse");
    }
}

/// The law: the in-code constructor is the same boundary as the parse —
/// an inverted ceiling is rejected with the same typed error, so no
/// construction path can hold a schedule that could never carry its own
/// starting size, and every value the type serializes parses back.
#[test]
fn the_reactive_config_constructor_rejects_an_inverted_ceiling() {
    let error = ReactiveDestroyConfig::new(nonzero_usize(3), nonzero_usize(2), nonzero_u64(5))
        .expect_err("a ceiling below the initial size must be rejected");
    assert_eq!(
        error,
        InvalidDestroyConfig::CeilingBelowInitial {
            initial: nonzero_usize(3),
            ceiling: nonzero_usize(2),
        }
    );

    // The closed loop the old public-field shape lacked: a code-built
    // value serializes to a document its own parser accepts.
    let config = SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(DestroyConfig::Reactive(reactive_config(2, 4, 50)))
        .freed(FreedConfig::RandomK)
        .phase_work(phase_work_config())
        .build();
    let serialized = toml::to_string(&config).expect("a config always serializes");
    let reparsed: SearchConfig = toml::from_str(&serialized).expect("round-trip");
    assert_eq!(reparsed, config);
}

/// The law: the reactive destroy travels the whole contract path — a
/// configured reactive run replays the hand-written reactive call structurally,
/// and diverges from the fixed schedule it grows away from, so
/// the mapping arm can neither drop the variant nor any of its three
/// fields.
#[test]
fn the_reactive_mapping_replays_the_hand_written_call() {
    let config = SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(DestroyConfig::Reactive(reactive_config(1, 3, 5)))
        .freed(FreedConfig::ConflictedK)
        .phase_work(phase_work_config())
        .build();
    let rng = DeterministicRng::new(2);
    let mut runs = RunSequence::new();

    let configured = solve_declared()
        .config(config.clone())
        .problem(six_queens())
        .rng(&rng)
        .runs(&mut runs)
        .maybe_retention(Some(RetentionPolicy::Full))
        .call()
        .expect("six queens has a non-zero variable count")
        .run_to_terminal();

    let direct_problem = six_queens();
    let resolved = resolve_full(&config, &direct_problem);
    let direct = solve_direct(DirectSolveRequest::new(
        resolved.clone(),
        direct_problem,
        ConflictedK,
        DestroySchedule::reactive(ReactiveDestroy {
            initial: DestroySize::new(nonzero_usize(1)),
            ceiling: DestroySize::new(nonzero_usize(3)),
            grow_after: nonzero_u64(5),
        }),
        AcceptancePolicy::greedy(),
        &rng,
    ));

    assert_eq!(configured.recorder().events(), direct.recorder().events());
    assert_eq!(configured.cause, direct.cause);
    assert_eq!(configured.rng, direct.rng);
    assert_eq!(
        configured.observers.policy(),
        direct.observers.policy(),
        "the configured and direct engines must recover the same adapted policy state",
    );
    assert!(
        configured.observers.policy().next_size() > DestroySize::new(nonzero_usize(1)),
        "the run must causally exercise engine-owned reactive growth",
    );

    // The schedule genuinely reacts on this instance: the same seed
    // under a fixed schedule at the initial size produces a different
    // trajectory, so the replay assertion above is not vacuously
    // satisfied by a schedule that never grew.
    let fixed = solve_direct(DirectSolveRequest::new(
        resolved,
        six_queens(),
        ConflictedK,
        DestroySchedule::fixed(DestroySize::new(nonzero_usize(1))),
        AcceptancePolicy::greedy(),
        &rng,
    ));
    assert_ne!(configured.recorder().events(), fixed.recorder().events());
}
