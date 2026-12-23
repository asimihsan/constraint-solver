// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of the configuration tree.
//!
//! A knob is real only when it travels the whole contract path: a
//! serialized document deserializes to the builder-built value, an
//! unknown field or invalid magnitude fails the parse, and a non-default
//! value changes observable run behavior through the config-to-runtime
//! mapping — which itself is pinned structurally to the hand-written
//! solve call it abbreviates.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use constraint_solver_lns::{
    AcceptancePolicy, ConflictedK, DestroySchedule, DestroySize, DeterministicRng, RandomK,
    RetentionPolicy, RunSequence,
};
use constraint_solver_lns_config::{
    AcceptanceConfig, DestroyConfig, FreedConfig, HistoryLength, SearchConfig, solve_declared,
};

mod support;
use support::{
    DirectSolveRequest, PHASE_WORK_TOML, nonzero_u64, nonzero_usize, phase_work_config,
    resolve_full, six_queens, solve_direct,
};

fn late_acceptance_config() -> SearchConfig {
    SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(DestroyConfig::Fixed {
            size: nonzero_usize(2),
        })
        .freed(FreedConfig::ConflictedK)
        .phase_work(phase_work_config())
        .acceptance(AcceptanceConfig::LateAcceptance {
            history: HistoryLength::try_from(20).expect("20 is a valid history length"),
        })
        .build()
}

/// The law: a serialized configuration round-trips to the builder-built
/// value — the document and the builder are two spellings of one tree.
#[test]
fn a_document_round_trips_to_the_builder_value() {
    let document = format!(
        "{}{}",
        "
budget_iterations = 200
destroy = { Fixed = { size = 2 } }
freed = \"ConflictedK\"

[acceptance.LateAcceptance]
history = 20
",
        PHASE_WORK_TOML
    );
    let parsed: SearchConfig = toml::from_str(&document).expect("the document is well-formed");
    assert_eq!(parsed, late_acceptance_config());

    let serialized = toml::to_string(&parsed).expect("a config always serializes");
    let reparsed: SearchConfig = toml::from_str(&serialized).expect("round-trip");
    assert_eq!(reparsed, parsed);
}

/// The law: omitted optional fields take the builder defaults — one
/// source of defaults for both spellings.
#[test]
fn omitted_fields_take_the_builder_defaults() {
    let document = format!(
        "{}{}",
        "
budget_iterations = 200
destroy = { Fixed = { size = 2 } }
freed = \"RandomK\"
",
        PHASE_WORK_TOML
    );
    let parsed: SearchConfig = toml::from_str(&document).expect("the document is well-formed");
    let built = SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(DestroyConfig::Fixed {
            size: nonzero_usize(2),
        })
        .freed(FreedConfig::RandomK)
        .phase_work(phase_work_config())
        .build();
    assert_eq!(parsed, built);
    assert_eq!(parsed.acceptance, AcceptanceConfig::Greedy);
    assert_eq!(parsed.stagnation, None);
}

/// The law: an unknown field fails the parse — a typo in a sweep
/// definition can never silently run the default it mistyped.
#[test]
fn unknown_fields_fail_the_parse() {
    let document = "
budget_iterations = 200
destroy = { Fixed = { size = 2 } }
    freed = \"ConflictedK\"
acceptance_history = 20
";
    let complete_document = format!("{document}{PHASE_WORK_TOML}");
    toml::from_str::<SearchConfig>(&complete_document)
        .expect_err("an unknown field must fail the parse");
}

/// The law: a zero magnitude at any nonzero leaf fails the parse — the
/// serde boundary is a second constructor and must validate like the
/// first.
#[test]
fn zero_magnitudes_fail_the_parse() {
    for document in [
        "budget_iterations = 0\ndestroy = { Fixed = { size = 2 } }\nfreed = \"RandomK\"",
        "budget_iterations = 200\ndestroy = { Fixed = { size = 0 } }\nfreed = \"RandomK\"",
        "budget_iterations = 200\ndestroy = { Fixed = { size = 2 } }\nfreed = \"RandomK\"\n\
         [acceptance.LateAcceptance]\nhistory = 0",
        "budget_iterations = 200\ndestroy = { Fixed = { size = 2 } }\nfreed = \"RandomK\"\nstagnation = 0",
        // An unbounded history would reach an unfailable ring allocation
        // and abort the process; the resource guard rejects it at parse.
        "budget_iterations = 200\ndestroy = { Fixed = { size = 2 } }\nfreed = \"RandomK\"\n\
         [acceptance.LateAcceptance]\nhistory = 1048577",
    ] {
        // On failure, expect_err prints the parsed config, identifying
        // which document wrongly parsed.
        let complete_document = format!("{document}{PHASE_WORK_TOML}");
        toml::from_str::<SearchConfig>(&complete_document)
            .expect_err("a zero magnitude must fail the parse");
    }
}

/// The law: the mapping is faithful — a configured run replays the
/// hand-written solve call structurally (events and terminal evidence).
#[test]
fn the_mapping_replays_the_hand_written_call() {
    let config = late_acceptance_config();
    let rng = DeterministicRng::new(41);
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
    let direct = solve_direct(DirectSolveRequest::new(
        resolve_full(&config, &direct_problem),
        direct_problem,
        ConflictedK,
        DestroySchedule::fixed(DestroySize::new(nonzero_usize(2))),
        AcceptancePolicy::late_acceptance(nonzero_usize(20)),
        &rng,
    ));

    assert_eq!(configured.recorder().events(), direct.recorder().events());
    assert_eq!(configured.cause, direct.cause);
    assert_eq!(configured.iterations, direct.iterations);
    assert_eq!(configured.rng, direct.rng);
}

/// The law: the `RandomK` freed rule travels the whole contract path —
/// a configured `RandomK` run replays the hand-written `RandomK` call
/// structurally, so swapping the mapping arm to `ConflictedK` goes red
/// here (the mutant every serde-level law would have survived).
#[test]
fn the_random_k_mapping_replays_the_hand_written_call() {
    let config = SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(DestroyConfig::Fixed {
            size: nonzero_usize(2),
        })
        .freed(FreedConfig::RandomK)
        .phase_work(phase_work_config())
        .build();
    let rng = DeterministicRng::new(41);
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
        RandomK,
        DestroySchedule::fixed(DestroySize::new(nonzero_usize(2))),
        AcceptancePolicy::greedy(),
        &rng,
    ));

    assert_eq!(configured.recorder().events(), direct.recorder().events());
    assert_eq!(configured.cause, direct.cause);
    assert_eq!(configured.rng, direct.rng);

    // The freed rules genuinely diverge on this instance: the same seed
    // under ConflictedK produces a different trajectory, so the replay
    // assertion above is not vacuously satisfied by rule-independence.
    let conflicted = solve_direct(DirectSolveRequest::new(
        resolved,
        six_queens(),
        ConflictedK,
        DestroySchedule::fixed(DestroySize::new(nonzero_usize(2))),
        AcceptancePolicy::greedy(),
        &rng,
    ));
    assert_ne!(
        configured.recorder().events(),
        conflicted.recorder().events()
    );
}

/// The law: the non-default acceptance value changes observable run
/// behavior through the mapping — the knob travels the whole contract
/// path, not just the serde surface.
#[test]
fn a_non_default_acceptance_changes_the_run() {
    let document = format!(
        "{}{}",
        "
budget_iterations = 200
destroy = { Fixed = { size = 2 } }
freed = \"ConflictedK\"

[acceptance.LateAcceptance]
history = 20
",
        PHASE_WORK_TOML
    );
    let late: SearchConfig = toml::from_str(&document).expect("the document is well-formed");
    let greedy = SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(DestroyConfig::Fixed {
            size: nonzero_usize(2),
        })
        .freed(FreedConfig::ConflictedK)
        .phase_work(phase_work_config())
        .build();

    let mut runs = RunSequence::new();
    let mut run = |config: &SearchConfig, seed: u64| {
        let report = solve_declared()
            .config(config.clone())
            .problem(six_queens())
            .rng(&DeterministicRng::new(seed))
            .runs(&mut runs)
            .maybe_retention(Some(RetentionPolicy::Full))
            .call()
            .expect("six queens has a non-zero variable count")
            .run_to_terminal();
        (report.recorder().events().to_vec(), report.cause)
    };

    // Both runs share the seed and start; only the deserialized
    // acceptance differs, and the trajectories diverge.
    let (late_events, _late_cause) = run(&late, 0);
    let (greedy_events, _greedy_cause) = run(&greedy, 0);
    assert_ne!(late_events, greedy_events);
}

/// The law: the diversified-late-acceptance arm travels the whole
/// contract path — a configured run replays the hand-written call structurally.
/// A trajectory comparison cannot pin the variant on this
/// fixture (see the closing assertion's comment), so the variant-swap
/// mutant in `to_policy` is killed by comparing the mapped policy
/// itself, history length included.
#[test]
fn the_diversified_mapping_replays_the_hand_written_call() {
    let history = HistoryLength::try_from(5).expect("5 is a valid history length");
    let config = SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(DestroyConfig::Fixed {
            size: nonzero_usize(2),
        })
        .freed(FreedConfig::ConflictedK)
        .phase_work(phase_work_config())
        .acceptance(AcceptanceConfig::DiversifiedLateAcceptance { history })
        .build();
    let rng = DeterministicRng::new(41);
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
    let direct = solve_direct(DirectSolveRequest::new(
        resolve_full(&config, &direct_problem),
        direct_problem,
        ConflictedK,
        DestroySchedule::fixed(DestroySize::new(nonzero_usize(2))),
        AcceptancePolicy::diversified_late_acceptance(nonzero_usize(5)),
        &rng,
    ));

    assert_eq!(configured.recorder().events(), direct.recorder().events());
    assert_eq!(configured.cause, direct.cause);
    assert_eq!(configured.rng, direct.rng);

    // A trajectory comparison cannot pin the variant on this fixture:
    // min-conflicts repair on n-queens proposes essentially no
    // candidates worse than current, so the diversified and plain
    // variants measurably coincide here (probed across instances and
    // seeds; the kernel's scripted laws are where the two are pinned
    // apart). The variant-swap mutant in `to_policy` is killed by the
    // mapped policy's own typed value instead — history length included,
    // which the trajectory could not have pinned either.
    assert_eq!(
        config.acceptance.to_policy(),
        AcceptancePolicy::diversified_late_acceptance(nonzero_usize(5)),
    );
}

/// The law: the diversified variant's serialized spelling travels the
/// parse boundary — a TOML document round-trips to the builder-built
/// value with a non-default history, and the resource guard applies to
/// this variant's leaf too.
#[test]
fn a_diversified_document_round_trips_to_the_builder_value() {
    let document = format!(
        "{}{}",
        "
budget_iterations = 200
destroy = { Fixed = { size = 2 } }
freed = \"ConflictedK\"

[acceptance.DiversifiedLateAcceptance]
history = 5
",
        PHASE_WORK_TOML
    );
    let parsed: SearchConfig = toml::from_str(&document).expect("the document is well-formed");
    let built = SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(DestroyConfig::Fixed {
            size: nonzero_usize(2),
        })
        .freed(FreedConfig::ConflictedK)
        .phase_work(phase_work_config())
        .acceptance(AcceptanceConfig::DiversifiedLateAcceptance {
            history: HistoryLength::try_from(5).expect("5 is a valid history length"),
        })
        .build();
    assert_eq!(parsed, built);

    let serialized = toml::to_string(&parsed).expect("a config always serializes");
    let reparsed: SearchConfig = toml::from_str(&serialized).expect("round-trip");
    assert_eq!(reparsed, parsed);

    let oversized_history = format!(
        "{}{}",
        "budget_iterations = 200\ndestroy = { Fixed = { size = 2 } }\nfreed = \"ConflictedK\"\n\
         [acceptance.DiversifiedLateAcceptance]\nhistory = 1048577",
        PHASE_WORK_TOML
    );
    toml::from_str::<SearchConfig>(&oversized_history)
        .expect_err("the resource guard applies to the diversified leaf");
}
