// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent fixtures for generic offline enumeration authority.
#![expect(
    clippy::assertions_on_result_states,
    clippy::expect_used,
    reason = "fixtures"
)]
use constraint_solver_core::{
    AggregateCoverage, CertificateDigest, CertifiedActionDomain, CheckpointAuthority,
    CompletionOracle, DomainClassification, DomainDimensionManifest, DomainScope,
    EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION, EnumerationRunIdentity, ExhaustivenessManifest,
    ExhaustivenessManifestValidationError, FiniteEnumeratedDimension, FiniteOccurrenceDecision,
    FiniteRunDisposition, FiniteSymbolicDimension, FiniteTreeDepth, LnsOperatorId,
    OperatorExhaustivenessManifest, OperatorRegistry, OracleValidationContext, ResumeError,
    ShardError, ShardMerger, ShardOutput, ShardRange, SymbolicAllLegalAssignmentsCertificate,
    SymbolicBackendResult, SymbolicInfeasibilityCertificate, SymbolicObjectivePolicy,
    SymbolicRequestRole, SymbolicTiePolicy, SymbolicValidationError, SymbolicValueCertificate,
    SymbolicVariableDomain, TreeExpansionAdapter, TreeNodeIdentity, TreePath, enumerate_finite,
    expand_tree, resume_finite, run_finite_until, validate_symbolic_result,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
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
        ordering_identity: "registry-dimension-value/v1".to_owned(),
        deduplication_identity: "semantic-fingerprint/v1".to_owned(),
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
                    cardinality: 4,
                    value_source_identity: "choices/v1".to_owned(),
                }),
            }],
        }],
    }
}
fn symbolic_manifest() -> ExhaustivenessManifest {
    let mut value = manifest();
    value.operators[0].dimensions[0].classification =
        DomainClassification::FiniteSymbolic(FiniteSymbolicDimension {
            variables: vec![
                SymbolicVariableDomain {
                    variable_id: "x".to_owned(),
                    values: vec!["0".to_owned(), "1".to_owned()],
                },
                SymbolicVariableDomain {
                    variable_id: "y".to_owned(),
                    values: vec!["a".to_owned(), "b".to_owned()],
                },
            ],
            proof_system_identity: "mock-proof/v1".to_owned(),
            objective: Some(SymbolicObjectivePolicy {
                objective_identity: "objective/v1".to_owned(),
                tie_policy: SymbolicTiePolicy::AllOptimalTies,
            }),
            domain_size_bound: 4,
        });
    value
}
fn context(value: &ExhaustivenessManifest, state: &str) -> OracleValidationContext {
    OracleValidationContext::new(value, state, "seed:7/stream:oracle/cursor:0")
        .expect("valid fixture context")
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
fn manifest_checks_registry_and_symbolic_cartesian_bounds() {
    assert_eq!(
        manifest().validate().ok().map(|item| item.coverage),
        Some(AggregateCoverage::FiniteOnly)
    );
    let mut duplicate = manifest();
    duplicate
        .registry
        .operator_ids
        .push(LnsOperatorId::from("operator-a"));
    assert!(matches!(
        duplicate.validate(),
        Err(ExhaustivenessManifestValidationError::DuplicateRegistryOperator { .. })
    ));
    let mut bad_bound = symbolic_manifest();
    if let DomainClassification::FiniteSymbolic(symbolic) =
        &mut bad_bound.operators[0].dimensions[0].classification
    {
        symbolic.domain_size_bound = 3;
    }
    assert!(bad_bound.validate().is_err());
    let mut duplicate_value = symbolic_manifest();
    if let DomainClassification::FiniteSymbolic(symbolic) =
        &mut duplicate_value.operators[0].dimensions[0].classification
    {
        symbolic.variables[0].values = vec!["0".to_owned(), "0".to_owned()];
    }
    assert!(duplicate_value.validate().is_err());
}

#[test]
fn finite_accounting_hashes_ordinal_alias_and_typed_rejection() {
    let outcome = enumerate_finite(scope(), 4, [1_u8, 1, 2, 3], |value| {
        if *value == 3 {
            Ok(FiniteOccurrenceDecision::Rejected {
                code: "hard-rejected".to_owned(),
                evidence: vec![9],
            })
        } else {
            Ok(candidate(*value))
        }
    })
    .expect("complete enumeration");
    assert_eq!(outcome.counts(), (4, 4, 1, 2, 1));
    let reordered = enumerate_finite(scope(), 4, [1_u8, 2, 1, 3], |value| {
        if *value == 3 {
            Ok(FiniteOccurrenceDecision::Rejected {
                code: "different-code".to_owned(),
                evidence: vec![9],
            })
        } else {
            Ok(candidate(*value))
        }
    })
    .expect("complete enumeration");
    assert_ne!(outcome.occurrence_digest(), reordered.occurrence_digest());

    let different_members = enumerate_finite(scope(), 4, [1_u8, 1, 4, 3], |value| {
        if *value == 3 {
            Ok(FiniteOccurrenceDecision::Rejected {
                code: "hard-rejected".to_owned(),
                evidence: vec![9],
            })
        } else {
            Ok(candidate(*value))
        }
    })
    .expect("complete enumeration");
    assert_eq!(outcome.counts(), different_members.counts());
    assert_ne!(
        outcome.retained_projection_digest(),
        different_members.retained_projection_digest()
    );
}

#[test]
fn symbolic_roles_distinguish_optimum_infeasible_all_legal_and_partial() {
    let value = symbolic_manifest();
    let identity = value.identity_digest().expect("valid manifest");
    let optimum = SymbolicBackendResult::ValueOptimality(SymbolicValueCertificate {
        manifest_identity: identity.clone(),
        model_identity: "model".to_owned(),
        objective_identity: "unique-optimum".to_owned(),
        backend_identity: "backend".to_owned(),
        checker_identity: "checker".to_owned(),
        returned_assignment_identity: "x=0".to_owned(),
        proof_digest: CertificateDigest::new([3; 32]),
    });
    assert!(validate_symbolic_result(SymbolicRequestRole::ValueOracle, optimum.clone()).is_ok());
    assert_eq!(
        validate_symbolic_result(SymbolicRequestRole::ExhaustiveTree, optimum),
        Err(SymbolicValidationError::ValueProofForTree)
    );
    let infeasible = SymbolicBackendResult::Infeasibility(SymbolicInfeasibilityCertificate {
        manifest_identity: identity.clone(),
        model_identity: "model".to_owned(),
        backend_identity: "backend".to_owned(),
        checker_identity: "checker".to_owned(),
        proof_digest: CertificateDigest::new([4; 32]),
        retained_projection_digest: serde_json::from_str(
            "[1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1]",
        )
        .expect("projection digest bytes"),
    });
    assert!(validate_symbolic_result(SymbolicRequestRole::ExhaustiveTree, infeasible).is_ok());
    let all = SymbolicBackendResult::AllLegalAssignments(SymbolicAllLegalAssignmentsCertificate {
        manifest_identity: identity,
        model_identity: "model".to_owned(),
        backend_identity: "backend".to_owned(),
        checker_identity: "checker".to_owned(),
        blocking_policy_identity: "projection-blocking/v1".to_owned(),
        full_assignment_count: 4,
        retained_projection_count: 2,
        rejected_projection_count: 1,
        aliased_projection_count: 1,
        full_assignment_digest: CertificateDigest::new([5; 32]),
        projection_digest: CertificateDigest::new([7; 32]),
        retained_projection_digest: serde_json::from_str(
            "[2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2]",
        )
        .expect("projection digest bytes"),
        exhaustion_proof_digest: CertificateDigest::new([6; 32]),
    });
    assert!(validate_symbolic_result(SymbolicRequestRole::ExhaustiveTree, all).is_ok());
    assert!(
        validate_symbolic_result(
            SymbolicRequestRole::ValueOracle,
            SymbolicBackendResult::Unknown
        )
        .is_err()
    );
    assert!(
        validate_symbolic_result(
            SymbolicRequestRole::ExhaustiveTree,
            SymbolicBackendResult::Truncated
        )
        .is_err()
    );
}

#[test]
fn pause_resume_is_authenticated_and_does_not_replay_prefix() {
    let value = manifest();
    let context = context(&value, "state/root");
    let members = [1_u8, 2, 3, 4];
    let run =
        EnumerationRunIdentity::new(&context, scope(), "source/v1", &members, |item| vec![*item])
            .expect("valid run");
    let authority =
        CheckpointAuthority::new("test-checkpoint-key/v1", [7; 32]).expect("valid authority");
    let paused = run_finite_until(
        &run,
        &authority,
        &members,
        2,
        |item| vec![*item],
        |item| Ok(candidate(*item)),
    )
    .expect("bounded run");
    let checkpoint = match paused {
        FiniteRunDisposition::Paused(checkpoint) => checkpoint,
        FiniteRunDisposition::Complete(_) => panic!("expected pause"),
    };
    let encoded = checkpoint.encode().expect("checkpoint encoding");
    let decoded = constraint_solver_core::FiniteEnumerationCheckpoint::decode(&encoded, &authority)
        .expect("authenticated checkpoint");
    let callbacks = Cell::new(0_u32);
    let resumed = resume_finite(
        &run,
        &authority,
        &members,
        &decoded,
        |item| vec![*item],
        |item| {
            callbacks.set(callbacks.get() + 1);
            Ok(candidate(*item))
        },
    )
    .expect("valid resume");
    let monolithic = enumerate_finite(scope(), 4, members, |item| Ok(candidate(*item)))
        .expect("monolithic result");
    assert_eq!(callbacks.get(), 2);
    assert_eq!(resumed, monolithic);
    let stale =
        EnumerationRunIdentity::new(&context, scope(), "source/v2", &members, |item| vec![*item])
            .expect("other run");
    assert_eq!(
        resume_finite(
            &stale,
            &authority,
            &members,
            &decoded,
            |item| vec![*item],
            |item| { Ok(candidate(*item)) }
        ),
        Err(ResumeError::StaleCheckpoint)
    );
    let mut corrupt = encoded;
    let last = corrupt.len() - 1;
    corrupt[last] ^= 1;
    assert!(
        constraint_solver_core::FiniteEnumerationCheckpoint::decode(&corrupt, &authority).is_err()
    );
}

#[test]
fn shards_require_exact_contiguous_same_run_and_merge_idempotently() {
    let value = manifest();
    let context = context(&value, "state/root");
    let members = [1_u8, 2, 3, 4];
    let run =
        EnumerationRunIdentity::new(&context, scope(), "source/v1", &members, |item| vec![*item])
            .expect("valid run");
    let first = ShardRange::new(0, 2).expect("valid range");
    let second = ShardRange::new(2, 4).expect("valid range");
    let mut merger = ShardMerger::new(&run, vec![second, first]).expect("exact partition");
    assert_eq!(merger.output_digest(), Err(ShardError::Missing));
    let first_output =
        ShardOutput::new(&run, first, vec![candidate(1), candidate(2)]).expect("shard");
    let second_output =
        ShardOutput::new(&run, second, vec![candidate(3), candidate(4)]).expect("shard");
    merger.merge(second_output).expect("out-of-order merge");
    merger.merge(first_output.clone()).expect("first merge");
    let conflicting =
        ShardOutput::new(&run, first, vec![candidate(8), candidate(9)]).expect("conflict");
    assert_eq!(
        merger.merge(conflicting),
        Err(ShardError::ConflictingDuplicate)
    );
    merger.merge(first_output).expect("idempotent duplicate");
    let monolithic = enumerate_finite(scope(), 4, [1_u8, 2, 3, 4], |item| Ok(candidate(*item)))
        .expect("monolithic");
    assert_eq!(
        merger.output_digest().ok(),
        Some(monolithic.occurrence_digest().clone())
    );
    assert_eq!(
        ShardMerger::new(
            &run,
            vec![
                ShardRange::new(0, 1).expect("range"),
                ShardRange::new(2, 4).expect("range"),
            ],
        ),
        Err(ShardError::NonContiguous)
    );
    let other =
        EnumerationRunIdentity::new(&context, scope(), "other", &members, |item| vec![*item])
            .expect("other run");
    let stale =
        ShardOutput::new(&other, first, vec![candidate(1), candidate(2)]).expect("stale shard");
    assert_eq!(merger.merge(stale), Err(ShardError::StaleRun));
}
struct InteriorMutableTree {
    value: ExhaustivenessManifest,
    observed: RefCell<Vec<(u8, u8)>>,
}

impl InteriorMutableTree {
    #[expect(
        clippy::big_endian_bytes,
        reason = "certificate fixture fingerprints preserve their established big-endian encoding"
    )]
    fn certificate(
        &self,
        state: u8,
        count: u64,
    ) -> constraint_solver_core::ValidatedCompletionCertificate {
        let context = context(&self.value, &format!("state/{state}"));
        let oracle = CompletionOracle::new();
        let constituent = oracle
            .certify_finite(
                &context,
                enumerate_finite(scope(), 4, 0..4_u64, |item| {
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
                .expect("complete node domain"),
            )
            .expect("finite domain certificate");
        oracle
            .certify_aggregate(&context, vec![constituent])
            .expect("aggregate domain certificate")
    }
}

impl TreeExpansionAdapter for InteriorMutableTree {
    type State = Rc<Cell<u8>>;
    type Action = u8;
    type Context = Rc<Cell<u8>>;

    fn clone_state(&self, state: &Self::State) -> Result<Self::State, String> {
        Ok(Rc::new(Cell::new(state.get())))
    }

    fn clone_context(&self, context: &Self::Context) -> Result<Self::Context, String> {
        Ok(Rc::new(Cell::new(context.get())))
    }

    fn node_identity(
        &self,
        state: &Self::State,
        context: &Self::Context,
        path: &TreePath,
    ) -> Result<TreeNodeIdentity, String> {
        Ok(TreeNodeIdentity {
            state_identity: format!("state/{}", state.get()),
            budget_identity: format!("budget/{}", context.get()),
            history_identity: "history/tree-test/v1".to_owned(),
            rng_identity: "seed:7/stream:tree/cursor:0".to_owned(),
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
        Ok(context(&self.value, &format!("state/{}", state.get())))
    }

    fn actions(
        &self,
        state: &mut Self::State,
        context: &mut Self::Context,
    ) -> Result<CertifiedActionDomain<Self::Action>, String> {
        self.observed
            .borrow_mut()
            .push((state.get(), context.get()));
        context.set(context.get() + 1);
        let actions = match state.get() {
            0 => vec![1, 2],
            1 => vec![1],
            _ => Vec::new(),
        };
        Ok(CertifiedActionDomain {
            certificate: self.certificate(
                state.get(),
                u64::try_from(actions.len()).map_err(|error| error.to_string())?,
            ),
            actions,
        })
    }

    fn apply(
        &self,
        state: &mut Self::State,
        context: &mut Self::Context,
        action: &Self::Action,
    ) -> Result<(), String> {
        state.set(state.get().checked_add(*action).ok_or("overflow")?);
        context.set(context.get() + 1);
        Ok(())
    }
}

#[test]
fn tree_certifies_root_boundaries_and_deep_cloned_sibling_contexts() {
    let adapter = InteriorMutableTree {
        value: manifest(),
        observed: RefCell::new(Vec::new()),
    };
    let report = expand_tree(
        &adapter,
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        FiniteTreeDepth::new(2),
    )
    .expect("complete certified tree");
    assert_eq!(report.nodes().len(), 4);
    assert!(
        report
            .nodes()
            .iter()
            .all(|node| { node.domain_certificate().evidence().validate(None).is_ok() })
    );
    assert_eq!(
        adapter.observed.borrow().as_slice(),
        &[(0, 0), (1, 2), (2, 4), (2, 2)]
    );
    let depth_zero = expand_tree(
        &adapter,
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        FiniteTreeDepth::new(0),
    )
    .expect("depth-zero root certificate");
    assert_eq!(depth_zero.nodes().len(), 1);
    assert!(depth_zero.nodes()[0].is_depth_boundary());
}
