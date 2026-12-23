// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared LNS harness for operator-policy comparison fixtures.
//!
//! Every Tier-A fixture is an integer-vector assignment problem: the domain
//! owns immutable instance data plus scoring/destroy/repair logic, and the
//! harness owns the [`LnsProblem`] plumbing, portfolio selector construction,
//! and timed [`run_lns`] execution so each policy runs on identical slots.

use std::{sync::Arc, time::Instant};

use crate::{
    entity_ids::{EntityIdCache, entity_index},
    policy_choice::PolicyChoice,
};

use crate::archetype::OperatorArchetype;
use constraint_solver_core::{
    BackendSlot, CpAssignment, DestroyOperatorKind, DirichletTsConfig, EntityId, EvaluatedScore,
    LnsOperatorAction, LnsOperatorSelector, LnsOptions, LnsProblem, LnsRepairBuildFailure,
    LnsRunError, Neighborhood, NeighborhoodSelector, OperatorSelectionConfigError,
    OperatorSelectionPolicy, OperatorSelectionSlot, RepairEvidence, UcbConfig, ViolationKey,
    ViolationSummary,
    repair::{
        RepairAssignment, RepairBackend, RepairBatch, RepairBatchBackend, RepairCapabilities,
        RepairResult, RepairSubproblem,
    },
    run_lns,
};
use thiserror::Error;

/// One destroy operator published by a comparison domain.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperatorSpec {
    /// Stable operator suffix, unique within the domain.
    pub id: &'static str,
    /// Static weight used by the static-weighted baseline policy.
    pub static_weight: u32,
    /// What this operator is *for*, shared across domains.
    ///
    /// Declared rather than inferred from [`Self::id`]: a rename must not
    /// silently change what an offline study concluded. See
    /// [`crate::archetype`].
    pub archetype: OperatorArchetype,
}

/// Domain contract for one comparison fixture family.
///
/// State is a dense `Vec<i64>` indexed by entity slot; the harness maps slots
/// to stable entity IDs and back, so destroy/repair logic works on indices.
pub trait ComparisonDomain: Clone + 'static {
    /// Stable fixture name recorded in LNS reports.
    fn fixture_name(&self) -> &str;
    /// Stable entity-ID prefix (entity IDs are `"{prefix}:{index}"`).
    fn entity_prefix(&self) -> &'static str;
    /// Number of assignable entity slots.
    ///
    /// Must equal `initial_values().len()`, and every index returned by
    /// [`destroy`](Self::destroy) must be below it. The harness addresses
    /// entities by index into both the value vector and the precomputed
    /// entity-ID set, so an implementation that breaks this silently drops
    /// entities instead of failing. [`run_case`] debug-asserts the length half.
    fn entity_count(&self) -> usize;
    /// Seed assignment produced by the instance generator.
    ///
    /// Length must equal [`entity_count`](Self::entity_count).
    fn initial_values(&self) -> Vec<i64>;
    /// Authoritative score for an assignment.
    fn score(&self, values: &[i64]) -> EvaluatedScore;
    /// Destroy operators, in canonical registration order.
    fn operators(&self) -> Vec<OperatorSpec>;
    /// Chooses entity slots to free for one destroy operator invocation.
    fn destroy(
        &self,
        operator_index: usize,
        values: &[i64],
        iteration: u64,
        seed: u64,
    ) -> Option<Vec<usize>>;
    /// Reassigns the freed slots in place, leaving other slots untouched.
    fn repair(&self, free: &[usize], values: &mut [i64]);
}

/// Typed failures while assembling or running one comparison case.
#[derive(Debug, Error)]
pub enum HarnessError {
    /// The portfolio selector rejected its configuration.
    #[error("comparison selector construction failed: {0}")]
    SelectorConfig(#[from] OperatorSelectionConfigError),
    /// The LNS run itself failed.
    #[error("comparison LNS run failed: {0}")]
    Run(#[from] Box<LnsRunError>),
}

/// Result of one fixture-policy-seed run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaseRunOutcome {
    /// Score levels before search.
    pub seed_score: Vec<i64>,
    /// Best score levels found within the budget.
    pub best_score: Vec<i64>,
    /// Accepted iteration count.
    pub accepted_count: u64,
    /// Rejected iteration count.
    pub rejected_count: u64,
    /// Iterations actually executed.
    pub iterations_run: usize,
    /// Wall-clock runtime of the run in microseconds.
    pub runtime_micros: u64,
}

/// Runs one fixture-policy-seed tuple with a deterministic iteration budget.
pub fn run_comparison_case<D: ComparisonDomain>(
    domain: &D,
    policy: PolicyChoice,
    seed: u64,
    iterations: u64,
) -> Result<CaseRunOutcome, HarnessError> {
    run_case(domain, policy.policy(), seed, iterations)
}

/// Runs one fixture-seed tuple under the seeded UCB policy with an explicit
/// tuning configuration for any fixture family.
pub fn run_ucb_tuning_case<D: ComparisonDomain>(
    domain: &D,
    config: UcbConfig,
    seed: u64,
    iterations: u64,
) -> Result<CaseRunOutcome, HarnessError> {
    run_case(
        domain,
        OperatorSelectionPolicy::Ucb { config },
        seed,
        iterations,
    )
}

/// Runs one fixture-seed `dirichlet-ts/v1` tuning case with an explicit config.
pub fn run_dirichlet_ts_tuning_case<D: ComparisonDomain>(
    domain: &D,
    config: DirichletTsConfig,
    seed: u64,
    iterations: u64,
) -> Result<CaseRunOutcome, HarnessError> {
    run_case(
        domain,
        OperatorSelectionPolicy::DirichletTs { config },
        seed,
        iterations,
    )
}

fn run_case<D: ComparisonDomain>(
    domain: &D,
    policy: OperatorSelectionPolicy,
    seed: u64,
    iterations: u64,
) -> Result<CaseRunOutcome, HarnessError> {
    // Reuse one precomputed entity-ID set across the case.
    debug_assert_eq!(
        domain.initial_values().len(),
        domain.entity_count(),
        "{}: ComparisonDomain requires initial_values().len() == entity_count(); \
         a mismatch silently drops entities from the ID set and the value vector",
        domain.fixture_name()
    );
    let entity_ids = EntityIdCache::new(domain.entity_prefix(), domain.entity_count());
    let mut problem = ComparisonProblem::new(domain.clone(), Arc::clone(&entity_ids));
    let mut selector = portfolio_selector(domain, policy)?;
    let backend = ComparisonRepairBackend {
        domain: domain.clone(),
        entity_ids,
    };
    let started_at = Instant::now();
    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(seed, iterations),
    )
    .map_err(Box::new)?;
    let runtime_micros = u64::try_from(started_at.elapsed().as_micros()).unwrap_or(u64::MAX);
    Ok(CaseRunOutcome {
        seed_score: report.seed_score.score.values().to_vec(),
        best_score: report.best_score.score.values().to_vec(),
        accepted_count: report.accepted_count,
        rejected_count: report.rejected_count,
        iterations_run: report.iterations.len(),
        runtime_micros,
    })
}

/// Builds the policy-specific selector over the domain's canonical slots.
///
/// Every policy sees the identical slot set in identical registration order;
/// only the top-level selection policy differs between comparison runs.
fn portfolio_selector<D: ComparisonDomain>(
    domain: &D,
    policy: OperatorSelectionPolicy,
) -> Result<LnsOperatorSelector<ComparisonProblem<D>>, OperatorSelectionConfigError> {
    let selector_id = format!("policy-comparison:{}", domain.fixture_name());
    let mut selector = LnsOperatorSelector::new(selector_id, policy);
    for (operator_index, spec) in domain.operators().into_iter().enumerate() {
        let action = LnsOperatorAction::new(
            format!("op:{}:{}", domain.fixture_name(), spec.id),
            DestroyOperatorKind::domain(format!("destroy:{}", spec.id)),
        );
        let slot = OperatorSelectionSlot::new(
            action,
            OperatorDestroySelector {
                domain: domain.clone(),
                operator_index,
            },
        )?
        .with_static_weight(spec.static_weight);
        selector = selector.with_slot(slot)?;
    }
    Ok(selector)
}

/// Dense integer-assignment problem state shared by every fixture family.
struct ComparisonProblem<D: ComparisonDomain> {
    domain: D,
    values: Vec<i64>,
    entity_ids: Arc<EntityIdCache>,
}

impl<D: ComparisonDomain> ComparisonProblem<D> {
    fn new(domain: D, entity_ids: Arc<EntityIdCache>) -> Self {
        let values = domain.initial_values();
        Self {
            domain,
            values,
            entity_ids,
        }
    }

    fn entity_index(&self, entity: &EntityId) -> Option<usize> {
        entity_index(self.domain.entity_prefix(), entity)
    }
}

impl<D: ComparisonDomain> LnsProblem for ComparisonProblem<D> {
    type RepairUndo = Vec<(usize, i64)>;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        self.domain.fixture_name()
    }

    fn current_score(&self) -> EvaluatedScore {
        self.domain.score(&self.values)
    }

    fn build_repair_subproblem(
        &self,
        neighborhood: &Neighborhood,
    ) -> Result<RepairSubproblem, LnsRepairBuildFailure> {
        let mut current = CpAssignment::default();
        for (index, value) in self.values.iter().enumerate() {
            let Some(entity) = self.entity_ids.get(index) else {
                continue;
            };
            current.insert(entity.clone(), *value);
        }
        Ok(RepairSubproblem::new(
            neighborhood.name.clone(),
            neighborhood.free_entities.clone(),
            self.current_score(),
        )
        .with_frozen_entities(neighborhood.frozen_entities.clone())
        .with_frozen_assignment(RepairAssignment::FiniteDomain(current))
        .with_evidence(RepairEvidence::NeighborhoodReason {
            reason: neighborhood.reason.clone(),
        }))
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        let mut undo = Vec::new();
        let RepairAssignment::FiniteDomain(assignment) = context.assignment else {
            return undo;
        };
        for (entity, value) in &assignment.values {
            let Some(index) = self.entity_index(entity) else {
                continue;
            };
            let Some(slot) = self.values.get_mut(index) else {
                continue;
            };
            undo.push((index, *slot));
            *slot = *value;
        }
        undo
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        for (index, value) in undo {
            if let Some(slot) = self.values.get_mut(index) {
                *slot = value;
            }
        }
    }

    fn top_violations(&self, limit: usize) -> Vec<ViolationSummary> {
        let score = self.domain.score(&self.values);
        let Some(violations) = score
            .score
            .values()
            .first()
            .copied()
            .filter(|total| *total > 0)
        else {
            return Vec::new();
        };
        std::iter::once(ViolationSummary::new(
            ViolationKey::new(format!("violation:{}", self.domain.fixture_name())),
            violations,
            format!("{} aggregate violation weight", self.domain.fixture_name()),
        ))
        .take(limit)
        .collect()
    }
}

/// One destroy operator exposed as an inner neighborhood selector.
struct OperatorDestroySelector<D> {
    domain: D,
    operator_index: usize,
}

impl<D: ComparisonDomain> NeighborhoodSelector<ComparisonProblem<D>>
    for OperatorDestroySelector<D>
{
    fn select(
        &mut self,
        problem: &ComparisonProblem<D>,
        iteration: u64,
        seed: u64,
    ) -> Option<Neighborhood> {
        let free = self
            .domain
            .destroy(self.operator_index, &problem.values, iteration, seed)?;
        if free.is_empty() {
            return None;
        }
        let free_entities: Vec<EntityId> = free
            .iter()
            .filter_map(|index| problem.entity_ids.get(*index).cloned())
            .collect();
        let frozen_entities = (0..self.domain.entity_count())
            .filter(|index| !free.contains(index))
            .filter_map(|index| problem.entity_ids.get(index).cloned())
            .collect();
        let operator = self
            .domain
            .operators()
            .get(self.operator_index)
            .map_or("unknown", |spec| spec.id);
        Some(
            Neighborhood::new(
                format!("{}:{operator}", self.domain.fixture_name()),
                free_entities,
            )
            .with_frozen_entities(frozen_entities)
            .with_reason(format!("destroy operator {operator}")),
        )
    }
}

/// Deterministic domain repair backend over the frozen current-state assignment.
struct ComparisonRepairBackend<D> {
    domain: D,
    entity_ids: Arc<EntityIdCache>,
}

impl<D: ComparisonDomain> ComparisonRepairBackend<D> {
    fn values_from_frozen_current(&self, subproblem: &RepairSubproblem) -> Option<Vec<i64>> {
        let Some(RepairAssignment::FiniteDomain(current)) = &subproblem.frozen_assignment else {
            return None;
        };
        let prefix = self.domain.entity_prefix();
        let mut values = self.domain.initial_values();
        for (entity, value) in &current.values {
            let index = entity_index(prefix, entity)?;
            *values.get_mut(index)? = *value;
        }
        Some(values)
    }
}

impl<D: ComparisonDomain> RepairBackend for ComparisonRepairBackend<D> {
    fn backend_name(&self) -> &'static str {
        "policy-comparison-domain-repair"
    }

    fn backend_slot(&self) -> BackendSlot {
        BackendSlot::new(5)
    }

    fn capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            finite_domain_variables: true,
            hard_constraints: true,
            weighted_objective: true,
            evidence: true,
            deterministic_limits: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair(&self, subproblem: &RepairSubproblem) -> RepairResult {
        let Some(mut values) = self.values_from_frozen_current(subproblem) else {
            return RepairResult::Unsupported {
                reason: "comparison repair requires a frozen finite-domain current assignment"
                    .to_owned(),
            };
        };
        let prefix = self.domain.entity_prefix();
        let free: Vec<usize> = subproblem
            .free_entities
            .iter()
            .filter_map(|entity| entity_index(prefix, entity))
            .collect();
        if free.is_empty() {
            return RepairResult::Unsupported {
                reason: "comparison repair received no recognizable free entities".to_owned(),
            };
        }
        self.domain.repair(&free, &mut values);
        let mut assignment = CpAssignment::default();
        for index in &free {
            let Some(value) = values.get(*index) else {
                continue;
            };
            let Some(entity) = self.entity_ids.get(*index) else {
                continue;
            };
            assignment.insert(entity.clone(), *value);
        }
        RepairResult::Repaired {
            evidence: vec![RepairEvidence::backend_diagnostic(format!(
                "policy-comparison-repair:{}",
                subproblem.name
            ))],
            assignment: RepairAssignment::FiniteDomain(assignment),
            score_estimate: Some(self.domain.score(&values).score),
        }
    }
}

impl<D: ComparisonDomain> RepairBatchBackend for ComparisonRepairBackend<D> {
    fn batch_backend_name(&self) -> &'static str {
        self.backend_name()
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        self.capabilities()
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        RepairBatch::from_repair_result(self.backend_name(), subproblem, self.repair(subproblem))
    }
}
