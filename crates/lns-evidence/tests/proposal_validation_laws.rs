// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Malformed JSON laws for generic projected proposal relations.

use constraint_solver_lns_evidence::{
    CandidateRelationsEvidence, ChangedValueEvidence, ProposalEvidenceValidation as _,
    ProposalEvidenceValidationError, RelationEdgeEvidence, RelationPrefixEvidence,
};

#[test]
fn malformed_projected_relation_json_is_rejected_by_structural_validation() {
    let facts = CandidateRelationsEvidence {
        prefix: RelationPrefixEvidence {
            requested: vec!["request".to_owned()],
            realized: vec!["realized".to_owned()],
            requested_to_realized: vec![RelationEdgeEvidence {
                left: "request".to_owned(),
                right: "realized".to_owned(),
            }],
        },
        changed: Vec::<ChangedValueEvidence<String, String>>::new(),
        changed_to_realized: Vec::new(),
    };
    let mut wire = serde_json::to_value(&facts).expect("facts serialize");
    wire["prefix"]["requested_to_realized"][0]["left"] = serde_json::json!("wrong");
    let decoded: CandidateRelationsEvidence<String, String, String, String> =
        serde_json::from_value(wire).expect("JSON shape remains valid");
    assert_eq!(
        decoded.validate_proposal(),
        Err(ProposalEvidenceValidationError::EdgeOutsideDomain)
    );
}
