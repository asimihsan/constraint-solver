// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Adversarial streaming-order and declared-projection fixtures.

use super::*;

#[derive(Clone)]
struct ScriptedStream {
    assignments: Vec<RawSymbolicAssignment>,
}

impl SymbolicDomainProofBackend for ScriptedStream {
    fn backend_identity(&self) -> &'static str {
        "scripted-canonical-adversary/v1"
    }

    fn run_symbolic_proof(
        &self,
        request: &ValidatedSymbolicCpRequest,
        _checkpoint: Option<&SymbolicProofCheckpoint>,
        _work_limit: u64,
    ) -> Result<SymbolicProofRunDisposition, SymbolicProofBackendError> {
        RawSymbolicProofEvidence::exhausted(
            request,
            self.backend_identity(),
            request.checker_identity(),
            self.assignments.clone(),
        )
        .map(SymbolicProofRunDisposition::Exhausted)
        .map_err(|_error| SymbolicProofBackendError::InvalidEvidence)
    }
}

impl StreamingSymbolicDomainProofBackend for ScriptedStream {
    fn run_symbolic_proof_stream(
        &self,
        request: &ValidatedSymbolicCpRequest,
        _checkpoint: Option<&SymbolicProofCheckpoint>,
        _work_limit: u64,
        sink: &mut dyn FnMut(RawSymbolicAssignment) -> Result<(), SymbolicProofBackendError>,
    ) -> Result<SymbolicProofStreamRunDisposition, SymbolicProofBackendError> {
        let mut digest = SymbolicProofStreamDigest::new();
        for assignment in &self.assignments {
            sink(assignment.clone())?;
            digest
                .push(assignment)
                .map_err(|_error| SymbolicProofBackendError::InvalidEvidence)?;
        }
        let (assignment_count, evidence_digest) = digest.finish();
        RawSymbolicProofStreamEvidence::new(
            request,
            self.backend_identity(),
            request.checker_identity(),
            constraint_solver_core::RawSymbolicProofStatus::Exhausted,
            assignment_count,
            evidence_digest,
        )
        .map(SymbolicProofStreamRunDisposition::Exhausted)
        .map_err(|_error| SymbolicProofBackendError::InvalidEvidence)
    }
}

#[derive(Clone, Copy)]
struct SerializeDeclaredProjection;

impl SymbolicProjectionEvaluator for SerializeDeclaredProjection {
    fn identity(&self) -> &str {
        "projection/v1"
    }

    fn evaluate(&self, projection: &SymbolicOrderedProjection) -> SymbolicProjectionDecision {
        assert!(
            projection.value("lane").is_none(),
            "undeclared lane must not reach candidate identity"
        );
        SymbolicProjectionDecision::Candidate {
            fingerprint: serde_json::to_vec(projection.values()).expect("projection bytes"),
        }
    }
}

#[test]
fn streaming_checker_rejects_noncanonical_duplicate_omitted_and_repeated_evidence() {
    let tree_request = request(SymbolicRequestRole::ExhaustiveTree);
    let canonical = raw_assignments();
    let mut reversed = canonical.clone();
    reversed.reverse();
    let adversaries = [
        reversed,
        vec![
            canonical[0].clone(),
            canonical[0].clone(),
            canonical[2].clone(),
            canonical[3].clone(),
        ],
        canonical[..3].to_vec(),
    ];
    for assignments in adversaries {
        let error = ExhaustiveSymbolicProofChecker::new(ProjectX)
            .check_stream(
                &ScriptedStream { assignments },
                &tree_request,
                None,
                u64::MAX,
            )
            .expect_err("noncanonical stream must fail");
        assert_eq!(error, SymbolicProofCheckError::IncompleteOrForeignEvidence);
    }

    let value_request = request(SymbolicRequestRole::ValueOracle);
    let repeated_nonoptimal = vec![
        canonical[0].clone(),
        canonical[1].clone(),
        canonical[2].clone(),
        canonical[2].clone(),
    ];
    let error = ExhaustiveSymbolicProofChecker::new(ProjectX)
        .check_stream(
            &ScriptedStream {
                assignments: repeated_nonoptimal,
            },
            &value_request,
            None,
            u64::MAX,
        )
        .expect_err("repeated nonoptimal assignment must fail");
    assert_eq!(error, SymbolicProofCheckError::IncompleteOrForeignEvidence);
}

#[test]
fn undeclared_symbolic_values_cannot_change_candidate_identity() {
    let request = request(SymbolicRequestRole::ExhaustiveTree);
    let evidence = RawSymbolicProofEvidence::exhausted(
        &request,
        "pumpkin",
        request.checker_identity(),
        raw_assignments(),
    )
    .expect("evidence");
    let checked = ExhaustiveSymbolicProofChecker::new(SerializeDeclaredProjection)
        .check(&request, &evidence)
        .expect("declared-only projection");
    assert_eq!(checked.accounting().retained_projection_count, 2);
    assert_eq!(checked.accounting().aliased_projection_count, 2);
}
