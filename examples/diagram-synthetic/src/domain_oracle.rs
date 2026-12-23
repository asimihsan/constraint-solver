// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License,
// v. 2.0. If a copy of the MPL was not distributed with this file, You can
// obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Offline exhaustive sidecar over the real label candidate-selection domain.

use std::{
    cell::{Cell, RefCell},
    num::NonZeroUsize,
};

use constraint_solver_core::{
    CandidateSelectionAssignment, CandidateSelectionPoolStatus, CandidateSelectionStatus,
    CertifiedActionDomain, CompletionOracle, CpSolveBudget, DomainClassification,
    DomainDimensionManifest, DomainScope, EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
    ExhaustivenessManifest, FiniteEnumeratedDimension, FiniteOccurrenceDecision, LnsOperatorId,
    MultiLevelScore, OperatorExhaustivenessManifest, OperatorRegistry, OracleValidationContext,
    TreeExpansionAdapter, TreeNodeIdentity, TreePath, check_candidate_selection_assignment,
    enumerate_finite, expand_tree,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;
use serde::Serialize;

use crate::{
    candidate_solve::pool_report as solve_pool,
    cp_repair::{LabelRepairProblem, cp_repair_proof_report},
};

mod hooks;
mod model;
mod tree_execution;
pub use hooks::DiagramOracleAdapterHooks;
use hooks::NoopDiagramOracleAdapterHooks;
pub use model::{
    DiagramOracleError, DiagramOracleEvidence, DiagramOracleMode, DiagramOracleNodeObservation,
    DiagramOracleRun, DiagramOracleTreeExecution,
};
pub use tree_execution::diagram_oracle_tree_bytes;

const OPERATOR_ID: &str = "diagram-label-assignment";
const DIMENSION_ID: &str = "complete-candidate-assignment";
const ACTION_COUNT: u64 = 3;
const ROOT_BUDGET: u64 = u64::MAX;

/// Runs the existing online fixture and returns its canonical full report bytes.
pub fn legacy_diagram_run_bytes() -> Result<Vec<u8>, DiagramOracleError> {
    let report = cp_repair_proof_report().map_err(|error| DiagramOracleError::legacy(&error))?;
    serde_json::to_vec(&report)
        .map_err(|error| DiagramOracleError::serialization("legacy diagram report", &error))
}

/// Runs an optional exhaustive pre-run sidecar, then the unchanged online path.
pub fn run_diagram_oracle(mode: DiagramOracleMode) -> Result<DiagramOracleRun, DiagramOracleError> {
    run_diagram_oracle_with_hooks(mode, &NoopDiagramOracleAdapterHooks)
}

/// Runs the diagram oracle with an injected adapter construction/callback probe.
pub fn run_diagram_oracle_with_hooks(
    mode: DiagramOracleMode,
    hooks: &dyn DiagramOracleAdapterHooks,
) -> Result<DiagramOracleRun, DiagramOracleError> {
    let (adapter_constructed, sidecar_callbacks, sidecar) = match mode {
        DiagramOracleMode::Disabled => (false, 0, None),
        DiagramOracleMode::Exhaustive { depth } => {
            let adapter = DiagramDomainAdapter::new(hooks)
                .map_err(|error| DiagramOracleError::sidecar(&error))?;
            let report = expand_tree(
                &adapter,
                LabelRepairProblem::seeded(CpSolveBudget::unbounded()),
                DiagramOracleContext::root(),
                depth,
            )
            .map_err(|error| DiagramOracleError::sidecar(&error))?;
            let evidence = DiagramOracleEvidence {
                depth: depth.get(),
                node_count: report.node_count(),
                edge_count: report.edge_count(),
                terminal_node_count: report.terminal_node_count(),
                domain_rebuilds: adapter.rebuilds.get(),
                callback_count: adapter.callbacks.get(),
                observations: adapter.observations.borrow().clone(),
            };
            (true, evidence.callback_count, Some(evidence))
        }
    };
    let legacy_bytes = legacy_diagram_run_bytes()?;
    Ok(DiagramOracleRun {
        legacy_bytes,
        adapter_constructed,
        sidecar_callbacks,
        sidecar,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the public tree trait requires crate-visible associated types"
)]
pub(crate) struct DiagramOracleAction {
    assignment: CandidateSelectionAssignment,
    backend_score: MultiLevelScore,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the public tree trait requires crate-visible associated types"
)]
pub(crate) struct DiagramOracleContext {
    remaining_budget: u64,
    rng_cursor: u64,
    proof_cursor: u64,
    checker_count: u64,
    lineage: Vec<String>,
    history: Vec<String>,
    archive: Vec<Vec<i64>>,
    reports: Vec<Vec<u8>>,
}

impl DiagramOracleContext {
    pub(super) const fn root() -> Self {
        Self {
            remaining_budget: ROOT_BUDGET,
            rng_cursor: 0,
            proof_cursor: 0,
            checker_count: 0,
            lineage: Vec::new(),
            history: Vec::new(),
            archive: Vec::new(),
            reports: Vec::new(),
        }
    }

    fn consume(&mut self) -> Result<(), String> {
        self.remaining_budget = self
            .remaining_budget
            .checked_sub(1)
            .ok_or_else(|| "diagram oracle deterministic budget exhausted".to_owned())?;
        self.rng_cursor = self
            .rng_cursor
            .checked_add(1)
            .ok_or_else(|| "diagram oracle RNG cursor overflow".to_owned())?;
        self.proof_cursor = self
            .proof_cursor
            .checked_add(1)
            .ok_or_else(|| "diagram oracle proof cursor overflow".to_owned())?;
        Ok(())
    }
}

struct DiagramDomainAdapter<'hooks> {
    hooks: &'hooks dyn DiagramOracleAdapterHooks,
    callbacks: Cell<u64>,
    rebuilds: Cell<u64>,
    observations: RefCell<Vec<DiagramOracleNodeObservation>>,
}

impl<'hooks> DiagramDomainAdapter<'hooks> {
    fn new(hooks: &'hooks dyn DiagramOracleAdapterHooks) -> Result<Self, String> {
        hooks.adapter_constructed()?;
        Ok(Self {
            hooks,
            callbacks: Cell::new(0),
            rebuilds: Cell::new(0),
            observations: RefCell::new(Vec::new()),
        })
    }

    fn callback(&self) -> Result<(), String> {
        self.hooks.adapter_callback()?;
        self.callbacks.set(
            self.callbacks
                .get()
                .checked_add(1)
                .ok_or_else(|| "diagram oracle callback counter overflow".to_owned())?,
        );
        Ok(())
    }
}

impl TreeExpansionAdapter for DiagramDomainAdapter<'_> {
    type State = LabelRepairProblem;
    type Action = DiagramOracleAction;
    type Context = DiagramOracleContext;

    fn clone_state(&self, state: &Self::State) -> Result<Self::State, String> {
        self.callback()?;
        self.hooks.clone_or_restore()?;
        Ok(state.clone())
    }

    fn clone_context(&self, context: &Self::Context) -> Result<Self::Context, String> {
        self.callback()?;
        self.hooks.clone_or_restore()?;
        Ok(context.clone())
    }

    fn node_identity(
        &self,
        state: &Self::State,
        context: &Self::Context,
        path: &TreePath,
    ) -> Result<TreeNodeIdentity, String> {
        self.callback()?;
        diagram_tree_node_identity(state, context, path)
    }

    fn validation_context(
        &self,
        state: &Self::State,
        context: &Self::Context,
        _path: &TreePath,
    ) -> Result<OracleValidationContext, String> {
        self.callback()?;
        validation_context(state, context)
    }

    fn actions(
        &self,
        state: &mut Self::State,
        context: &mut Self::Context,
    ) -> Result<CertifiedActionDomain<Self::Action>, String> {
        self.callback()?;
        self.hooks.domain_generation()?;
        let manifest = manifest(state)?;
        let validation = validation_context_for_manifest(&manifest, state, context)?;
        let problem = LabelRepairProblem::full_assignment_problem();
        let requested =
            NonZeroUsize::new(4).ok_or_else(|| "pool request must be non-zero".to_owned())?;
        let pool = solve_pool(
            &PumpkinCandidateSelectionBackend,
            &problem,
            CpSolveBudget::unbounded(),
            requested,
        );
        if pool.status() != CandidateSelectionStatus::Optimal
            || pool.pool_status() != CandidateSelectionPoolStatus::Exhausted
            || pool.returned_count()
                != usize::try_from(ACTION_COUNT).map_err(|error| error.to_string())?
            || pool.solutions().len() != pool.returned_count()
        {
            return Err(format!(
                "Pumpkin did not exhaust the label action domain: {pool:#?}"
            ));
        }
        self.hooks.checker()?;
        for solution in pool.solutions() {
            let check = check_candidate_selection_assignment(
                &problem,
                &solution.assignment,
                "diagram-domain-oracle-generation",
            );
            if !check.valid {
                return Err(format!(
                    "generated action failed independent checking: {check:#?}"
                ));
            }
        }
        let actions = pool
            .solutions()
            .iter()
            .map(|solution| DiagramOracleAction {
                assignment: solution.assignment.clone(),
                backend_score: solution.score.clone(),
            })
            .collect::<Vec<_>>();
        let scope =
            DomainScope::new(OPERATOR_ID, DIMENSION_ID).map_err(|error| error.to_string())?;
        self.hooks.serialization()?;
        let outcome = enumerate_finite(scope, ACTION_COUNT, &actions, |action| {
            serde_json::to_vec(&action.assignment)
                .map(|fingerprint| FiniteOccurrenceDecision::Candidate { fingerprint })
                .map_err(
                    |error| constraint_solver_core::FiniteEnumerationFailure::Callback {
                        message: error.to_string(),
                    },
                )
        })
        .map_err(|error| error.to_string())?;
        let oracle = CompletionOracle::new();
        let constituent = oracle
            .certify_finite(&validation, outcome)
            .map_err(|error| error.to_string())?;
        let certificate = oracle
            .certify_aggregate(&validation, vec![constituent])
            .map_err(|error| error.to_string())?;
        let rebuild_ordinal = self.rebuilds.get();
        self.rebuilds.set(
            rebuild_ordinal
                .checked_add(1)
                .ok_or_else(|| "diagram oracle rebuild counter overflow".to_owned())?,
        );
        self.observations.borrow_mut().push(observation(
            rebuild_ordinal,
            state,
            context,
            &manifest,
        )?);
        context.checker_count = context
            .checker_count
            .checked_add(ACTION_COUNT)
            .ok_or_else(|| "diagram oracle checker counter overflow".to_owned())?;
        context.reports.push(
            serde_json::to_vec(&pool.deterministic_projection())
                .map_err(|error| error.to_string())?,
        );
        context.consume()?;
        Ok(CertifiedActionDomain {
            actions,
            certificate,
        })
    }

    fn apply(
        &self,
        state: &mut Self::State,
        context: &mut Self::Context,
        action: &Self::Action,
    ) -> Result<(), String> {
        self.callback()?;
        self.hooks.action_application()?;
        let problem = LabelRepairProblem::full_assignment_problem();
        self.hooks.checker()?;
        let check = check_candidate_selection_assignment(
            &problem,
            &action.assignment,
            "diagram-domain-oracle-apply",
        );
        if !check.valid {
            return Err(format!(
                "applied action failed independent checking: {check:#?}"
            ));
        }
        state.apply_checked_assignment(action.assignment.clone());
        let score = state.score();
        if score.score.values() != action.backend_score.values() {
            return Err("domain rescore disagreed with Pumpkin candidate score".to_owned());
        }
        self.hooks.serialization()?;
        let action_identity =
            serde_json::to_string(&action.assignment).map_err(|error| error.to_string())?;
        context.lineage.push(action_identity.clone());
        context.history.push(action_identity);
        context.archive.push(score.score.values().to_vec());
        context
            .reports
            .push(serde_json::to_vec(&(check, score)).map_err(|error| error.to_string())?);
        context.checker_count = context
            .checker_count
            .checked_add(1)
            .ok_or_else(|| "diagram oracle checker counter overflow".to_owned())?;
        context.consume()
    }
}

fn manifest(state: &LabelRepairProblem) -> Result<ExhaustivenessManifest, String> {
    let state_identity = state_identity(state)?;
    Ok(ExhaustivenessManifest {
        schema_version: EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
        schema_identity: "schema:diagram-domain-oracle/v1".to_owned(),
        operator_registry_identity: "registry:diagram-domain-oracle/v1".to_owned(),
        model_state_identity: state_identity,
        configuration_identity: "config:diagram-domain-oracle/v1".to_owned(),
        work_policy_identity: "work:diagram-domain-oracle/unbounded-pumpkin/v1".to_owned(),
        generator_identity: "generator:pumpkin-candidate-pool/v1".to_owned(),
        ordering_identity: "ordering:pumpkin-score-stable-id/v1".to_owned(),
        deduplication_identity: "dedup:pumpkin-complete-assignment/v1".to_owned(),
        proof_checker_identity: "checker:diagram-domain-oracle/v1".to_owned(),
        sampling_policy_identity: "sampling:not-applicable/v1".to_owned(),
        registry: OperatorRegistry {
            operator_ids: vec![LnsOperatorId::from(OPERATOR_ID)],
        },
        operators: vec![OperatorExhaustivenessManifest {
            operator_id: LnsOperatorId::from(OPERATOR_ID),
            dimensions: vec![DomainDimensionManifest {
                dimension_id: DIMENSION_ID.to_owned(),
                classification: DomainClassification::FiniteEnumerated(FiniteEnumeratedDimension {
                    cardinality: ACTION_COUNT,
                    value_source_identity: "pumpkin:complete-label-assignment-pool/v1".to_owned(),
                }),
            }],
        }],
    })
}

fn validation_context(
    state: &LabelRepairProblem,
    context: &DiagramOracleContext,
) -> Result<OracleValidationContext, String> {
    validation_context_for_manifest(&manifest(state)?, state, context)
}

fn diagram_tree_node_identity(
    state: &LabelRepairProblem,
    context: &DiagramOracleContext,
    path: &TreePath,
) -> Result<TreeNodeIdentity, String> {
    let manifest = manifest(state)?;
    let context_identity = serde_json::to_string(context).map_err(|error| error.to_string())?;
    Ok(TreeNodeIdentity {
        state_identity: state_identity(state)?,
        budget_identity: context_identity.clone(),
        history_identity: context_identity.clone(),
        rng_identity: context_identity.clone(),
        proof_session_identity: context_identity,
        manifest_identity: manifest
            .identity_digest()
            .map_err(|error| error.to_string())?,
        path: path.clone(),
    })
}

fn validation_context_for_manifest(
    manifest: &ExhaustivenessManifest,
    state: &LabelRepairProblem,
    context: &DiagramOracleContext,
) -> Result<OracleValidationContext, String> {
    OracleValidationContext::new(
        manifest,
        state_identity(state)?,
        serde_json::to_string(context).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

fn state_identity(state: &LabelRepairProblem) -> Result<String, String> {
    serde_json::to_string(&(state.assignment(), state.score())).map_err(|error| error.to_string())
}

fn observation(
    rebuild_ordinal: u64,
    state: &LabelRepairProblem,
    context: &DiagramOracleContext,
    manifest: &ExhaustivenessManifest,
) -> Result<DiagramOracleNodeObservation, String> {
    let depth = u32::try_from(context.lineage.len()).map_err(|error| error.to_string())?;
    let manifest_identity = manifest
        .identity_digest()
        .map_err(|error| error.to_string())?;
    Ok(DiagramOracleNodeObservation {
        rebuild_ordinal,
        depth,
        state_identity: state_identity(state)?,
        manifest_identity,
        lineage: context.lineage.clone(),
        remaining_budget: context.remaining_budget,
        rng_cursor: context.rng_cursor,
        proof_cursor: context.proof_cursor,
        history_len: context.history.len(),
        archive_len: context.archive.len(),
        report_len: context.reports.len(),
        checker_count: context.checker_count,
    })
}
