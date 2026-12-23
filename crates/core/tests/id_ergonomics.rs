// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Stable-ID ergonomics contract tests.

use std::collections::{BTreeMap, HashSet};

use constraint_solver_core::{
    AssignmentId, CandidateRef, CandidateSelectionAssignment, CpAssignment, EntityId, ModelSourceId,
};

#[test]
fn stable_ids_support_borrowed_lookup_without_temporary_ids() {
    let entity = EntityId::from("entity:label");
    let source = ModelSourceId::from("source:layout");
    let assignment = AssignmentId::from("assignment:golden");

    assert_eq!(entity.as_ref(), "entity:label");
    assert_eq!(source.as_ref(), "source:layout");
    assert_eq!(assignment.as_ref(), "assignment:golden");

    let mut entity_map = BTreeMap::new();
    let expected_value = 7_i32;
    entity_map.insert(entity, expected_value);
    assert_eq!(entity_map.get("entity:label"), Some(&expected_value));

    let mut source_map = BTreeMap::new();
    source_map.insert(source, "layout fixture");
    assert_eq!(source_map.get("source:layout"), Some(&"layout fixture"));

    let mut assignment_map = BTreeMap::new();
    assignment_map.insert(assignment, true);
    assert_eq!(assignment_map.get("assignment:golden"), Some(&true));
}

#[test]
fn assignments_accept_borrowed_lookup_keys() {
    let mut cp_assignment = CpAssignment::default();
    cp_assignment.insert(EntityId::from("x"), 3);
    let owned_cp_key = String::from("x");

    assert_eq!(cp_assignment.get("x"), Some(3));
    assert_eq!(cp_assignment.get(&owned_cp_key), Some(3));
    assert_eq!(cp_assignment.get("missing"), None);

    let mut candidate_assignment = CandidateSelectionAssignment::default();
    candidate_assignment.insert(EntityId::from("route:a"), EntityId::from("path:direct"));
    let owned_candidate_key = String::from("route:a");

    assert_eq!(
        candidate_assignment.get("route:a"),
        Some(&EntityId::from("path:direct"))
    );
    assert_eq!(
        candidate_assignment.get(&owned_candidate_key),
        Some(&EntityId::from("path:direct"))
    );
    assert_eq!(candidate_assignment.get("route:missing"), None);
}

#[test]
fn candidate_refs_are_hashable_scoped_keys() {
    let reference = CandidateRef::new("route:a", "path:direct");
    let mut seen = HashSet::new();

    seen.insert(reference.clone());

    assert!(seen.contains(&reference));
}
