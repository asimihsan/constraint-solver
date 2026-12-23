// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Adversarial authority-boundary fixtures for offline enumeration.
#![expect(
    clippy::expect_used,
    reason = "fixtures unwrap construction that is not under test"
)]

use constraint_solver_core::{
    AggregateCoverage, BoundaryFace, CertificateDigest, CertifiedActionDomain, CheckpointAuthority,
    CompletionOracle, DomainClassification, DomainDimensionManifest, DomainScope,
    EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION, EnumerationCheckpoint, EnumerationRunIdentity,
    ExhaustivenessManifest, FiniteEnumeratedDimension, FiniteEnumerationFailure,
    FiniteOccurrenceDecision, FiniteRunDisposition, FiniteTreeDepth, LnsOperatorId,
    OperatorExhaustivenessManifest, OperatorRegistry, OracleValidationContext, ResumeError,
    SamplingStratum, ShardError, ShardMerger, ShardOutput, ShardRange, TreeExpansionAdapter,
    TreeNodeIdentity, TreePath, canonical_port_position, canonical_port_positions,
    enumerate_finite, enumerate_stratified, expand_tree, run_finite_until,
};

fn manifest() -> ExhaustivenessManifest {
    let operator_id = LnsOperatorId::from("operator-a");
    ExhaustivenessManifest {
        schema_version: EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
        schema_identity: "schema/v1".to_owned(),
        operator_registry_identity: "registry/v1".to_owned(),
        model_state_identity: "model/v1".to_owned(),
        configuration_identity: "config/v1".to_owned(),
        work_policy_identity: "work/v1".to_owned(),
        generator_identity: "generator/v1".to_owned(),
        ordering_identity: "ordering/v1".to_owned(),
        deduplication_identity: "dedup/v1".to_owned(),
        proof_checker_identity: "checker/v1".to_owned(),
        sampling_policy_identity: "sampling/v1".to_owned(),
        registry: OperatorRegistry {
            operator_ids: vec![operator_id.clone()],
        },
        operators: vec![OperatorExhaustivenessManifest {
            operator_id,
            dimensions: vec![DomainDimensionManifest {
                dimension_id: "choice".to_owned(),
                classification: DomainClassification::FiniteEnumerated(FiniteEnumeratedDimension {
                    cardinality: 2,
                    value_source_identity: "source/v1".to_owned(),
                }),
            }],
        }],
    }
}

fn context(value: &ExhaustivenessManifest, state: &str) -> OracleValidationContext {
    OracleValidationContext::new(value, state, "seed:7/stream:0").expect("valid context")
}

fn authority(identity: &str, byte: u8) -> CheckpointAuthority {
    CheckpointAuthority::new(identity, [byte; 32]).expect("valid authority")
}

fn candidate(value: u8) -> FiniteOccurrenceDecision {
    FiniteOccurrenceDecision::Candidate {
        fingerprint: vec![value],
    }
}
fn scope() -> DomainScope {
    DomainScope::new("operator-a", "choice").expect("valid fixture scope")
}

#[test]
fn face_ports_preserve_ordinals_and_checked_u32_boundaries() {
    let positions = canonical_port_positions(BoundaryFace::North, 3).expect("valid ports");
    assert_eq!(positions[1].ordinal, 2);
    assert_eq!(positions[1].value.numerator, 1);
    assert_eq!(positions[1].value.denominator, 2);
    canonical_port_position(BoundaryFace::East, 2, 0).expect_err("zero count");
    canonical_port_positions(BoundaryFace::South, u32::MAX).expect_err("overflow");
}

#[test]
fn finite_only_manifest_rejects_sampled_and_hybrid_construction() {
    let value = manifest();
    let validation_context = context(&value, "state/root");
    let oracle = CompletionOracle::new();
    let finite_outcome = enumerate_finite(scope(), 2, [1_u8, 2], |item| Ok(candidate(*item)))
        .expect("finite outcome");
    let finite = oracle
        .certify_finite(&validation_context, finite_outcome)
        .expect("finite certificate");
    let finite_claims = finite.projected_domain_claims();
    assert_eq!(finite_claims.len(), 1);
    assert_eq!(finite_claims[0].scope(), &scope());
    assert_eq!(finite_claims[0].count(), 2);
    let sampled_outcome = enumerate_stratified(
        scope(),
        vec![SamplingStratum {
            identity: "low".to_owned(),
            requested_count: 1,
        }],
        [("low".to_owned(), 7_u8)],
        |item| vec![*item],
    )
    .expect("sampled outcome");
    let sampled = oracle.certify_sampled(
        &validation_context,
        sampled_outcome,
        "eligible/v1",
        "seed:7/stream:0",
    );
    sampled.expect_err("finite scope rejects sampled evidence");
    let other_finite = oracle
        .certify_finite(
            &validation_context,
            enumerate_finite(scope(), 2, [3_u8, 4], |item| Ok(candidate(*item)))
                .expect("finite outcome"),
        )
        .expect("finite certificate");
    oracle
        .certify_aggregate(&validation_context, vec![finite, other_finite])
        .expect_err("duplicate finite scope cannot assemble an aggregate");
    assert_eq!(
        value.validate().expect("valid manifest").coverage,
        AggregateCoverage::FiniteOnly
    );
}

#[test]
fn full_source_and_keyed_checkpoint_reject_substitution_and_wrong_authority() {
    let value = manifest();
    let validation_context = context(&value, "state/root");
    let original = [1_u8, 2];
    let changed = [1_u8, 3];
    let run = EnumerationRunIdentity::new(
        &validation_context,
        scope(),
        "source/v1",
        &original,
        |item| vec![*item],
    )
    .expect("bound run");
    let checkpoint_authority = authority("checkpoint-key/v1", 7);
    assert_eq!(
        run_finite_until(
            &run,
            &checkpoint_authority,
            &changed,
            1,
            |item| vec![*item],
            |item| Ok(candidate(*item)),
        ),
        Err(ResumeError::SourceMismatch)
    );
    let paused = run_finite_until(
        &run,
        &checkpoint_authority,
        &original,
        1,
        |item| vec![*item],
        |item| Ok(candidate(*item)),
    )
    .expect("pause");
    let FiniteRunDisposition::Paused(checkpoint) = paused else {
        panic!("expected pause");
    };
    let encoded = checkpoint.encode().expect("encoding");
    constraint_solver_core::FiniteEnumerationCheckpoint::decode(
        &encoded,
        &authority("checkpoint-key/v1", 8),
    )
    .expect_err("wrong secret must fail");
    constraint_solver_core::FiniteEnumerationCheckpoint::decode(
        &encoded,
        &authority("other-key/v1", 7),
    )
    .expect_err("wrong key identity must fail");
}

#[test]
fn shards_bind_the_full_source_digest() {
    let value = manifest();
    let validation_context = context(&value, "state/root");
    let original = [1_u8, 2];
    let changed = [1_u8, 3];
    let original_run = EnumerationRunIdentity::new(
        &validation_context,
        scope(),
        "source/v1",
        &original,
        |item| vec![*item],
    )
    .expect("original run");
    let changed_run = EnumerationRunIdentity::new(
        &validation_context,
        scope(),
        "source/v1",
        &changed,
        |item| vec![*item],
    )
    .expect("changed run");
    let range = ShardRange::new(0, 2).expect("range");
    let mut merger = ShardMerger::new(&original_run, vec![range]).expect("merger");
    let output = ShardOutput::new(&changed_run, range, vec![candidate(1), candidate(3)])
        .expect("changed output");
    assert_eq!(merger.merge(output), Err(ShardError::StaleRun));
}

fn node_identity(value: &ExhaustivenessManifest) -> TreeNodeIdentity {
    TreeNodeIdentity {
        state_identity: "state/root".to_owned(),
        budget_identity: "budget/remaining:7".to_owned(),
        history_identity: "history/root".to_owned(),
        rng_identity: "seed:7/stream:0".to_owned(),
        proof_session_identity: "proof/session:1".to_owned(),
        manifest_identity: value.identity_digest().expect("manifest"),
        path: TreePath::root(),
    }
}

#[test]
fn generic_checkpoint_validates_exact_cursor_work_frontier_session_and_mac() {
    let value = manifest();
    let node = node_identity(&value);
    let checkpoint_authority = authority("checkpoint-key/v1", 7);
    let checkpoint = EnumerationCheckpoint::new(
        &checkpoint_authority,
        node.clone(),
        "next/action:2",
        3,
        "frontier/digest:abc",
        CertificateDigest::new([2; 32]),
    )
    .expect("sealed checkpoint");
    assert!(
        checkpoint
            .validate_resume(
                &checkpoint_authority,
                &node,
                "next/action:2",
                4,
                "frontier/digest:abc",
            )
            .is_err()
    );
    assert!(
        checkpoint
            .validate_resume(
                &authority("checkpoint-key/v1", 8),
                &node,
                "next/action:2",
                3,
                "frontier/digest:abc",
            )
            .is_err()
    );
}

#[test]
fn sampled_digest_accounts_for_rejected_value_and_typed_disposition() {
    let strata = || {
        vec![SamplingStratum {
            identity: "low".to_owned(),
            requested_count: 0,
        }]
    };
    let first = enumerate_stratified(scope(), strata(), [("low".to_owned(), 1_u8)], |item| {
        vec![*item]
    })
    .expect("rejected sample");
    let second = enumerate_stratified(scope(), strata(), [("low".to_owned(), 2_u8)], |item| {
        vec![*item]
    })
    .expect("rejected sample");
    assert_ne!(first.sample_digest(), second.sample_digest());
    assert_eq!(
        first.retained_projection_digest(),
        second.retained_projection_digest()
    );
    let ordered = enumerate_stratified(
        scope(),
        vec![SamplingStratum {
            identity: "low".to_owned(),
            requested_count: 1,
        }],
        [("low".to_owned(), 2_u8), ("low".to_owned(), 1_u8)],
        |item| vec![*item],
    )
    .expect("ordered sample");
    let reversed = enumerate_stratified(
        scope(),
        vec![SamplingStratum {
            identity: "low".to_owned(),
            requested_count: 1,
        }],
        [("low".to_owned(), 1_u8), ("low".to_owned(), 2_u8)],
        |item| vec![*item],
    )
    .expect("reversed sample");
    assert_eq!(ordered, reversed);
    assert_eq!(
        ordered.retained_projection_digest(),
        reversed.retained_projection_digest()
    );
    assert_eq!(
        enumerate_stratified::<u8, _>(scope(), Vec::new(), [], |item| vec![*item]),
        Err(FiniteEnumerationFailure::InvalidStrata)
    );
    assert_eq!(
        enumerate_stratified(
            scope(),
            vec![
                SamplingStratum {
                    identity: "same".to_owned(),
                    requested_count: 1,
                },
                SamplingStratum {
                    identity: "same".to_owned(),
                    requested_count: 1,
                },
            ],
            [],
            |item: &u8| vec![*item],
        ),
        Err(FiniteEnumerationFailure::InvalidStrata)
    );
}

struct TreeAdapter {
    value: ExhaustivenessManifest,
    context_mismatch: bool,
    cardinality_mismatch: bool,
    terminal: bool,
}

impl TreeAdapter {
    #[expect(
        clippy::big_endian_bytes,
        reason = "certificate fixture fingerprints preserve their established big-endian encoding"
    )]
    fn certificate(
        validation_context: &OracleValidationContext,
        count: u64,
    ) -> constraint_solver_core::ValidatedCompletionCertificate {
        let outcome = enumerate_finite(scope(), 2, 0..2_u64, |item| {
            if *item < count {
                Ok(FiniteOccurrenceDecision::Candidate {
                    fingerprint: item.to_be_bytes().to_vec(),
                })
            } else {
                Ok(FiniteOccurrenceDecision::Rejected {
                    code: "not-applicable".to_owned(),
                    evidence: item.to_be_bytes().to_vec(),
                })
            }
        })
        .expect("finite outcome");
        let oracle = CompletionOracle::new();
        let constituent = oracle
            .certify_finite(validation_context, outcome)
            .expect("finite certificate");
        oracle
            .certify_aggregate(validation_context, vec![constituent])
            .expect("aggregate certificate")
    }
}

impl TreeExpansionAdapter for TreeAdapter {
    type State = u8;
    type Action = u8;
    type Context = ();

    fn clone_state(&self, state: &Self::State) -> Result<Self::State, String> {
        Ok(*state)
    }

    fn clone_context(&self, _context: &Self::Context) -> Result<Self::Context, String> {
        Ok(())
    }

    fn node_identity(
        &self,
        state: &Self::State,
        _context: &Self::Context,
        path: &TreePath,
    ) -> Result<TreeNodeIdentity, String> {
        Ok(TreeNodeIdentity {
            state_identity: format!("state/{state}"),
            budget_identity: "tree-test-budget/v1".to_owned(),
            history_identity: "tree-test-history/v1".to_owned(),
            rng_identity: "seed:7/stream:0".to_owned(),
            proof_session_identity: "tree-test-proof/v1".to_owned(),
            manifest_identity: self
                .value
                .identity_digest()
                .map_err(|error| error.to_string())?,
            path: path.clone(),
        })
    }

    fn validation_context(
        &self,
        state: &Self::State,
        _context: &Self::Context,
        _path: &TreePath,
    ) -> Result<OracleValidationContext, String> {
        Ok(context(&self.value, &format!("state/{state}")))
    }

    fn actions(
        &self,
        state: &mut Self::State,
        _context: &mut Self::Context,
    ) -> Result<CertifiedActionDomain<Self::Action>, String> {
        let actions = if self.terminal { Vec::new() } else { vec![1] };
        let certificate_count = if self.cardinality_mismatch {
            0
        } else {
            u64::try_from(actions.len()).map_err(|error| error.to_string())?
        };
        let state_identity = if self.context_mismatch {
            "state/wrong".to_owned()
        } else {
            format!("state/{state}")
        };
        let certificate_context = context(&self.value, &state_identity);
        Ok(CertifiedActionDomain {
            actions,
            certificate: Self::certificate(&certificate_context, certificate_count),
        })
    }

    fn apply(
        &self,
        state: &mut Self::State,
        _context: &mut Self::Context,
        action: &Self::Action,
    ) -> Result<(), String> {
        *state = state.checked_add(*action).ok_or("overflow")?;
        Ok(())
    }
}

#[test]
fn tree_rejects_wrong_context_and_action_cardinality() {
    for adapter in [
        TreeAdapter {
            value: manifest(),
            context_mismatch: true,
            cardinality_mismatch: false,
            terminal: false,
        },
        TreeAdapter {
            value: manifest(),
            context_mismatch: false,
            cardinality_mismatch: true,
            terminal: false,
        },
    ] {
        expand_tree(&adapter, 0, (), FiniteTreeDepth::new(0))
            .expect_err("invalid tree authority must fail");
    }
}

#[test]
fn explicit_tree_stack_handles_max_depth_when_root_is_terminal() {
    let adapter = TreeAdapter {
        value: manifest(),
        context_mismatch: false,
        cardinality_mismatch: false,
        terminal: true,
    };
    let report = expand_tree(&adapter, 0, (), FiniteTreeDepth::new(u32::MAX))
        .expect("terminal root does not recurse");
    assert_eq!(report.node_count(), 1);
    assert_eq!(report.terminal_node_count(), 1);
}
