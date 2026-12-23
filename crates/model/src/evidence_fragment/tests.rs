// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

const ALPHA: EvidenceNamespace = EvidenceNamespace::new("test.alpha");
const BETA: EvidenceNamespace = EvidenceNamespace::new("test.beta");

struct Participant {
    namespace: EvidenceNamespace,
    accepted: u32,
}

impl EvidenceContributor for Participant {
    fn evidence_namespace(&self) -> EvidenceNamespace {
        self.namespace
    }

    fn contribute(&self) -> Result<EvidenceFragment, EvidenceError> {
        EvidenceFragment::new(
            self.namespace,
            1,
            &serde_json::json!({ "accepted": self.accepted }),
        )
    }
}

/// The open-closed law: a collector accepts a contributor it has no variant
/// for. If this ever requires touching the collector, extension has closed
/// again -- which is the defect the fixed decision-event type already has.
#[test]
fn a_collector_accepts_a_contributor_it_has_no_knowledge_of() {
    let mut fragments = EvidenceFragments::new();

    fragments
        .collect_from(&Participant {
            namespace: ALPHA,
            accepted: 6,
        })
        .expect("a fresh namespace is accepted");
    fragments
        .collect_from(&Participant {
            namespace: BETA,
            accepted: 37,
        })
        .expect("a second distinct namespace is accepted");

    assert_eq!(fragments.namespaces(), ["test.alpha", "test.beta"]);
    assert_eq!(
        fragments
            .get(ALPHA)
            .map(|fragment| &fragment.payload["accepted"]),
        Some(&serde_json::json!(6_i32))
    );
}

/// Collision must fail construction, never overwrite.
///
/// An overwrite produces a bundle that looks complete while silently missing a
/// contributor -- the same class as a backend reporting `undeclared`
/// capabilities and shipping.
#[test]
fn a_duplicate_namespace_is_a_construction_error_not_an_overwrite() {
    let mut fragments = EvidenceFragments::new();
    fragments
        .collect_from(&Participant {
            namespace: ALPHA,
            accepted: 6,
        })
        .expect("first contributor is accepted");

    let error = fragments
        .collect_from(&Participant {
            namespace: ALPHA,
            accepted: 99,
        })
        .expect_err("the second claim on a namespace must be refused");

    assert_eq!(
        error,
        EvidenceError::DuplicateNamespace {
            namespace: "test.alpha".into()
        }
    );
    assert_eq!(
        fragments
            .get(ALPHA)
            .map(|fragment| &fragment.payload["accepted"]),
        Some(&serde_json::json!(6_i32)),
        "the first contributor's evidence must survive the refusal"
    );
}

/// Fragments round-trip, so a bundle written by one revision is readable by
/// another without the reader knowing the payload shapes.
#[test]
fn fragments_round_trip_without_the_reader_knowing_the_payloads() {
    let mut fragments = EvidenceFragments::new();
    fragments
        .collect_from(&Participant {
            namespace: ALPHA,
            accepted: 6,
        })
        .expect("accepted");

    let wire = serde_json::to_string(&fragments).expect("fragments serialize");
    let restored: EvidenceFragments = serde_json::from_str(&wire).expect("fragments deserialize");

    assert_eq!(restored, fragments);
}

/// A contributor whose payload cannot serialize reports which namespace failed,
/// rather than losing the whole collection.
#[test]
fn a_failed_payload_names_its_namespace() {
    struct Unserializable;
    impl EvidenceContributor for Unserializable {
        fn evidence_namespace(&self) -> EvidenceNamespace {
            ALPHA
        }
        fn contribute(&self) -> Result<EvidenceFragment, EvidenceError> {
            // JSON object keys must be strings, so a tuple-keyed map has no
            // representation. (`f64::NAN` does NOT work here: serde_json maps
            // it to `null` rather than failing.)
            let payload: BTreeMap<(u8, u8), u8> = BTreeMap::from([((1, 2), 3)]);
            EvidenceFragment::new(ALPHA, 1, &payload)
        }
    }

    let error = EvidenceFragments::new()
        .collect_from(&Unserializable)
        .expect_err("a non-representable payload must fail");

    assert!(
        matches!(&error, EvidenceError::Payload { namespace, .. } if namespace == "test.alpha"),
        "the failing namespace must be named: {error}"
    );
}
