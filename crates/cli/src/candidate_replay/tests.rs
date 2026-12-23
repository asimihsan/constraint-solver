// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_core::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem, CandidateSelectionValidationCause,
};
use proptest::prelude::*;

use super::{CandidateSelectionReplay, ReplayError, ReplayProvenance};

const SAT: &str = include_str!("../../../../benchmarks/candidate-selection/replays/tiny-sat.json");
const UNSAT: &str =
    include_str!("../../../../benchmarks/candidate-selection/replays/tiny-unsat.json");
const MALFORMED: &str =
    include_str!("../../../../benchmarks/candidate-selection/replays/dangling-conflict.json");

fn synthetic_problem(name: &str, conflict_only: bool) -> CandidateSelectionProblem {
    let item = |id: &str| {
        CandidateSelectionItem::new(
            id,
            (0_u32..if conflict_only { 1_u32 } else { 2_u32 })
                .map(|choice| CandidateSelectionCandidate::new(format!("{id}{choice}")))
                .collect(),
        )
    };
    CandidateSelectionProblem::new(name)
        .with_items([item("a"), item("b")])
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "a0"),
            CandidateRef::new("b", "b0"),
        ))
}

fn fixture_provenance(fixture: &str) -> ReplayProvenance {
    ReplayProvenance::SyntheticGenerated {
        generator: "crates/cli/src/candidate_replay/tests.rs::synthetic_problem".into(),
        fixture: fixture.into(),
    }
}

#[test]
fn accepted_fixtures_match_independent_regeneration() {
    for (blob, name, conflict_only) in [(SAT, "tiny-sat", false), (UNSAT, "tiny-unsat", true)] {
        let model = synthetic_problem(name, conflict_only);
        let generated = CandidateSelectionReplay::new(model.clone(), fixture_provenance(name))
            .expect("the synthetic problem validates");
        let fixture = CandidateSelectionReplay::from_json(blob.as_bytes())
            .expect("the frozen fixture must validate");
        assert_eq!(
            fixture.model().problem(),
            &model,
            "the fixture model drifted"
        );
        let canonical = generated.to_json().expect("the model serializes");
        let canonical_json: serde_json::Value =
            serde_json::from_slice(&canonical).expect("generated JSON parses");
        let fixture_json: serde_json::Value =
            serde_json::from_str(blob).expect("fixture JSON parses");
        assert_eq!(
            canonical_json, fixture_json,
            "the fixture no longer regenerates"
        );
    }
}

#[test]
fn rejects_dangling_conflicts_and_stale_digests_on_distinct_boundaries() {
    let malformed = CandidateSelectionReplay::from_json(MALFORMED.as_bytes())
        .expect_err("a dangling reference must fail model validation");
    assert!(
        matches!(
            malformed,
            ReplayError::Model(error)
                if matches!(error.validation_cause(), CandidateSelectionValidationCause::MissingCandidate { .. })
        ),
        "the model's typed missing reference must reach the replay boundary"
    );
    let stale = SAT.replace("tiny-sat", "renamed");
    assert!(
        matches!(
            CandidateSelectionReplay::from_json(stale.as_bytes()),
            Err(ReplayError::ProblemChecksum { .. })
        ),
        "a structurally valid edited model must fail checksum verification"
    );
}

#[test]
fn rejects_positional_envelopes() {
    let fixture: serde_json::Value = serde_json::from_str(SAT).expect("fixture JSON parses");
    let bytes = serde_json::to_vec(&[
        &fixture["schema_version"],
        &fixture["provenance"],
        &fixture["problem_sha256"],
        &fixture["problem"],
    ])
    .expect("positional control serializes");
    assert!(
        matches!(
            CandidateSelectionReplay::from_json(&bytes),
            Err(ReplayError::EnvelopeObject)
        ),
        "the named wire format requires an object"
    );
}

#[test]
fn rejects_unknown_nested_fields_missing_version_and_invalid_provenance() {
    let unknown = SAT.replace(r#""id": "a0""#, r#""id": "a0", "typo": false"#);
    assert!(
        matches!(
            CandidateSelectionReplay::from_json(unknown.as_bytes()),
            Err(ReplayError::UnknownField { path }) if path.rsplit_once('.').is_some_and(|(_, field)| field == "typo")
        ),
        "unknown model fields must not be discarded"
    );
    let missing = SAT.replace(r#""schema_version": 1,"#, "");
    assert!(
        matches!(
            CandidateSelectionReplay::from_json(missing.as_bytes()),
            Err(ReplayError::Json(_))
        ),
        "schema_version is mandatory"
    );
    let unsupported = SAT.replace(r#""schema_version": 1"#, r#""schema_version": 2"#);
    assert!(
        matches!(
            CandidateSelectionReplay::from_json(unsupported.as_bytes()),
            Err(ReplayError::SchemaVersion { observed: 2 })
        ),
        "a future schema must not be accepted"
    );
    let invalid = SAT.replace(
        r#""kind": "synthetic_generated",
    "generator": "crates/cli/src/candidate_replay/tests.rs::synthetic_problem",
    "fixture": "tiny-sat""#,
        r#""kind": "normalized_capture",
    "source_revision": "main",
    "capture_id": "tiny-sat""#,
    );
    assert!(
        matches!(
            CandidateSelectionReplay::from_json(invalid.as_bytes()),
            Err(ReplayError::CaptureRevision { revision }) if revision == "main"
        ),
        "the capture receipt must identify an exact producer revision"
    );
}

proptest! {
    #[test]
    fn source_permutations_have_the_same_checked_problem(
        reverse_items in any::<bool>(),
        reverse_candidates in any::<bool>(),
        reverse_conflicts in any::<bool>(),
        reverse_endpoints in any::<bool>(),
    ) {
        let mut canonical = synthetic_problem("permutations", false)
            .with_conflict(CandidateConflict::new(
                CandidateRef::new("a", "a1"),
                CandidateRef::new("b", "b1"),
            ));
        let reference = CandidateSelectionReplay::new(canonical.clone(), fixture_provenance("generated"))
            .expect("valid reference replay");
        if reverse_items {
            canonical.items.reverse();
        }
        if reverse_candidates {
            for item in &mut canonical.items {
                item.candidates.reverse();
            }
        }
        if reverse_conflicts {
            canonical.conflicts.reverse();
        }
        if reverse_endpoints {
            for conflict in &mut canonical.conflicts {
                std::mem::swap(&mut conflict.left, &mut conflict.right);
            }
        }
        let permuted = CandidateSelectionReplay::new(canonical, fixture_provenance("generated"))
            .expect("valid permuted replay");
        prop_assert_eq!(permuted.model().problem(), reference.model().problem());
        prop_assert_eq!(permuted.to_json().expect("serializable"), reference.to_json().expect("serializable"));
    }
}
