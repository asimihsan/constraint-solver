// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use crate::{
    CandidateSelectionRepairAssemblyError, DeclaredTrialRefusal, EntityId,
    LnsRepairBuildFailureEvidence, TrialRefusalEvidence,
};
use evidence_sink::CapturedEvidence;

fn cause() -> CandidateSelectionRepairAssemblyError {
    CandidateSelectionRepairAssemblyError::MissingFrozenCandidate {
        item: EntityId::from("item:diagnostic-owner"),
        candidate: EntityId::from("candidate:diagnostic-owner"),
    }
}

fn assert_shared(original: &CapturedEvidence, cloned: &CapturedEvidence) {
    assert!(
        std::ptr::eq(original, cloned),
        "cloning an LNS diagnostic must share the existing sealed operands"
    );
}

fn assert_separate(original: &CapturedEvidence, independent: &CapturedEvidence) {
    assert!(
        !std::ptr::eq(original, independent),
        "independently obtained diagnostics must exercise content equality"
    );
}

const fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn objective_refusal_clones_share_produced_and_decoded_operands() {
    assert_send_sync::<DeclaredTrialRefusal>();
    assert_send_sync::<TrialRefusalEvidence>();
    let refusal = DeclaredTrialRefusal::from_cause(cause()).expect("capture typed refusal");
    let produced = refusal.clone().into_evidence();
    assert_shared(refusal.evidence(), produced.evidence());
    assert_shared(produced.evidence(), produced.clone().evidence());

    let independently_produced = DeclaredTrialRefusal::from_cause(cause())
        .expect("capture independent typed refusal")
        .into_evidence();
    assert_separate(produced.evidence(), independently_produced.evidence());
    assert_eq!(produced, independently_produced);

    let wire = serde_json::to_vec(&produced).expect("encode whole refusal");
    let decoded: TrialRefusalEvidence =
        serde_json::from_slice(&wire).expect("decode whole refusal");
    let independently_decoded: TrialRefusalEvidence =
        serde_json::from_slice(&wire).expect("decode independent whole refusal");
    assert_separate(decoded.evidence(), independently_decoded.evidence());
    assert_eq!(decoded, independently_decoded);
    assert_eq!(decoded, produced);
    let cloned = decoded.clone();
    assert_shared(decoded.evidence(), cloned.evidence());
    assert_eq!(serde_json::to_vec(&cloned).expect("encode clone"), wire);
}

#[test]
fn repair_build_clones_share_produced_and_decoded_operands() {
    assert_send_sync::<crate::LnsRepairBuildFailure>();
    assert_send_sync::<LnsRepairBuildFailureEvidence>();
    let failure = cause().into_lns_build_failure();
    let produced = failure.clone().into_evidence();
    assert_shared(failure.evidence(), produced.evidence());
    assert_shared(produced.evidence(), produced.clone().evidence());

    let independently_produced = cause().into_lns_build_failure().into_evidence();
    assert_separate(produced.evidence(), independently_produced.evidence());
    assert_eq!(produced, independently_produced);

    let wire = serde_json::to_vec(&produced).expect("encode whole repair-build failure");
    let decoded: LnsRepairBuildFailureEvidence =
        serde_json::from_slice(&wire).expect("decode whole repair-build failure");
    let independently_decoded: LnsRepairBuildFailureEvidence =
        serde_json::from_slice(&wire).expect("decode independent whole repair-build failure");
    assert_separate(decoded.evidence(), independently_decoded.evidence());
    assert_eq!(decoded, independently_decoded);
    assert_eq!(decoded, produced);
    let cloned = decoded.clone();
    assert_shared(decoded.evidence(), cloned.evidence());
    assert_eq!(serde_json::to_vec(&cloned).expect("encode clone"), wire);
}
