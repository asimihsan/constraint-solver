// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Scoped candidate-option repair assembly.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    CandidateSelectionAssignment, CandidateSelectionItem, CandidateSelectionProblem, CpSolveBudget,
    EntityId, RepairPoolOptions,
};

use super::{
    super::{NeighborhoodScope, RepairEvidence, RepairMode},
    CandidateSelectionRepairAssemblyError, CandidateSelectionRepairValidationContext,
    CandidateSelectionRepairValidator, FrozenConflictPruning,
    compound::CompoundRepairCandidate,
    compound_metadata::validate_compound_candidates,
    scoping::{
        detailed_pruning_evidence, has_candidate, is_pruned, pruned_candidates_by_item,
        scoped_costs, scoped_evidence,
    },
    validated::{ScopedCandidateSelectionRepair, ValidatedCandidateSelectionRepairAssembly},
};

/// Unvalidated request to assemble one scoped candidate-option repair.
///
/// A domain builds this request after it has generated a full
/// [`CandidateSelectionProblem`], captured the current
/// [`CandidateSelectionAssignment`], and selected a [`NeighborhoodScope`].
///
/// This value is intentionally not enough to build a [`crate::RepairSubproblem`].
/// Call [`Self::validate`] or [`Self::validate_with_validators`] first. The
/// resulting [`ValidatedCandidateSelectionRepairAssembly`] is the type-state
/// boundary that records successful runtime validation.
#[derive(Clone, Debug, Eq, PartialEq, bon::Builder)]
pub struct CandidateSelectionRepairAssembly {
    /// Full domain-owned option model before neighborhood scoping.
    problem: CandidateSelectionProblem,
    /// Reference assignment used to freeze out-of-scope context.
    reference_assignment: CandidateSelectionAssignment,
    /// Neighborhood scope selected for repair.
    scope: NeighborhoodScope,
    /// Candidate-selection items assigned by the repair backend.
    ///
    /// When absent, the assembly uses `scope.free_entities` as the decision
    /// items. Compound repairs should set this when decision items are
    /// synthetic and the free entities are domain entities changed by repair.
    decision_items: Option<Vec<EntityId>>,
    /// Frozen candidate-selection decision items used only for reference-assignment
    /// assignment and frozen-conflict pruning.
    ///
    /// When absent, the assembly uses `scope.frozen_entities` for the legacy
    /// one-domain-entity-per-decision-item path.
    frozen_decision_items: Option<Vec<EntityId>>,
    /// Repair mode requested for the scoped subproblem.
    #[builder(default = RepairMode::Feasibility)]
    mode: RepairMode,
    /// Deterministic backend budget for the scoped subproblem.
    #[builder(default = CpSolveBudget::unbounded())]
    budget: CpSolveBudget,
    /// Requested repair candidate pool size.
    #[builder(default = RepairPoolOptions::default())]
    repair_pool: RepairPoolOptions,
    /// Extra typed evidence supplied by the domain adapter.
    #[builder(default)]
    evidence: Vec<RepairEvidence>,
    /// Explicit metadata for compound candidates.
    #[builder(default)]
    compound_candidates: Vec<CompoundRepairCandidate>,
}

impl CandidateSelectionRepairAssembly {
    /// Validates generic and scoped candidate-selection repair invariants.
    ///
    /// Validation checks that the full option model is valid, every free and
    /// frozen scope entity exists in that model, frozen entities have reference
    /// choices, frozen choices still exist in their item, and pruning against
    /// frozen context leaves every free item with at least one candidate.
    pub fn validate(
        self,
    ) -> Result<ValidatedCandidateSelectionRepairAssembly, CandidateSelectionRepairAssemblyError>
    {
        self.validate_with_validators(&[])
    }

    /// Validates generic invariants and domain-supplied callbacks.
    ///
    /// Validators receive a typed borrowed view over the full problem, scoped
    /// repair model, frozen assignment, and frozen-context pruning map. They
    /// should validate domain-owned invariants that are intentionally absent
    /// from the generic candidate-selection model, such as route metadata or
    /// geometric feasibility.
    ///
    /// Prefer passing validators for one validation call instead of storing
    /// callbacks in the request. The request remains plain owned data, while a
    /// validator can still borrow domain state for the duration of validation.
    pub fn validate_with_validators(
        self,
        validators: &[&dyn CandidateSelectionRepairValidator],
    ) -> Result<ValidatedCandidateSelectionRepairAssembly, CandidateSelectionRepairAssemblyError>
    {
        let scoped = self.scoped_candidate_selection_repair()?;
        let context = CandidateSelectionRepairValidationContext::new(
            &self.problem,
            &self.reference_assignment,
            &self.scope,
            self.decision_items(),
            self.frozen_decision_items(),
            &scoped.problem,
            &scoped.frozen_assignment,
            &scoped.pruning,
            &scoped.compound_candidates,
        );
        for validator in validators {
            validator.validate(context).map_err(|failure| {
                CandidateSelectionRepairAssemblyError::DomainValidation { failure }
            })?;
        }
        Ok(ValidatedCandidateSelectionRepairAssembly {
            scope: self.scope,
            mode: self.mode,
            budget: self.budget,
            repair_pool: self.repair_pool,
            evidence: self.evidence,
            scoped,
        })
    }

    fn scoped_candidate_selection_repair(
        &self,
    ) -> Result<ScopedCandidateSelectionRepair, CandidateSelectionRepairAssemblyError> {
        self.problem.validate()?;
        self.validate_scope_structure()?;
        let item_by_id = self.item_by_id();
        let free_items = Self::checked_scope_items(
            &item_by_id,
            self.decision_items(),
            true,
            self.decision_items.is_some(),
        )?;
        let frozen_assignment =
            self.frozen_assignment_for_scope(&item_by_id, self.frozen_decision_items())?;
        let pruning = self.frozen_conflict_pruning(&frozen_assignment);
        let problem = self.scoped_problem(&free_items, &frozen_assignment, &pruning)?;
        let compound_candidates = validate_compound_candidates(
            &self.problem,
            &problem,
            &self.scope.free_entities,
            self.has_explicit_decision_scope(),
            &self.compound_candidates,
        )?;
        let evidence = scoped_evidence(&self.problem, &problem, &frozen_assignment, &pruning);
        let report_evidence = detailed_pruning_evidence(&pruning);
        Ok(ScopedCandidateSelectionRepair {
            problem,
            decision_items: self.decision_items().to_vec(),
            frozen_assignment,
            pruning,
            compound_candidates,
            evidence,
            report_evidence,
        })
    }

    fn validate_scope_structure(&self) -> Result<(), CandidateSelectionRepairAssemblyError> {
        Self::validate_disjoint_scope(
            &self.scope.free_entities,
            &self.scope.frozen_entities,
            CandidateSelectionRepairAssemblyError::EmptyFreeScope,
            |item| CandidateSelectionRepairAssemblyError::DuplicateFreeItem { item },
            |item| CandidateSelectionRepairAssemblyError::DuplicateFrozenItem { item },
            |item| CandidateSelectionRepairAssemblyError::FreeFrozenScopeOverlap { item },
        )?;
        self.validate_decision_scope_structure()
    }

    fn validate_decision_scope_structure(
        &self,
    ) -> Result<(), CandidateSelectionRepairAssemblyError> {
        Self::validate_disjoint_scope(
            self.decision_items(),
            self.frozen_decision_items(),
            CandidateSelectionRepairAssemblyError::EmptyDecisionScope,
            |item| CandidateSelectionRepairAssemblyError::DuplicateDecisionItem { item },
            |item| CandidateSelectionRepairAssemblyError::DuplicateFrozenDecisionItem { item },
            |item| CandidateSelectionRepairAssemblyError::DecisionFrozenScopeOverlap { item },
        )
    }

    fn validate_disjoint_scope(
        active_items: &[EntityId],
        preserved_items: &[EntityId],
        empty_error: CandidateSelectionRepairAssemblyError,
        duplicate_active_error: impl Fn(EntityId) -> CandidateSelectionRepairAssemblyError,
        duplicate_preserved_error: impl Fn(EntityId) -> CandidateSelectionRepairAssemblyError,
        overlap_error: impl Fn(EntityId) -> CandidateSelectionRepairAssemblyError,
    ) -> Result<(), CandidateSelectionRepairAssemblyError> {
        if active_items.is_empty() {
            return Err(empty_error);
        }

        let mut active = BTreeSet::new();
        for item in active_items {
            if !active.insert(item.clone()) {
                return Err(duplicate_active_error(item.clone()));
            }
        }

        let mut preserved = BTreeSet::new();
        for item in preserved_items {
            if !preserved.insert(item.clone()) {
                return Err(duplicate_preserved_error(item.clone()));
            }
            if active.contains(item) {
                return Err(overlap_error(item.clone()));
            }
        }
        Ok(())
    }

    fn decision_items(&self) -> &[EntityId] {
        self.decision_items
            .as_deref()
            .unwrap_or(&self.scope.free_entities)
    }

    fn frozen_decision_items(&self) -> &[EntityId] {
        self.frozen_decision_items
            .as_deref()
            .unwrap_or(&self.scope.frozen_entities)
    }

    const fn has_explicit_decision_scope(&self) -> bool {
        self.decision_items.is_some() || self.frozen_decision_items.is_some()
    }

    fn item_by_id(&self) -> BTreeMap<&str, &CandidateSelectionItem> {
        self.problem
            .items
            .iter()
            .map(|item| (item.id.as_str(), item))
            .collect()
    }

    fn checked_scope_items<'problem>(
        item_by_id: &BTreeMap<&str, &'problem CandidateSelectionItem>,
        scope_items: &[EntityId],
        free_scope: bool,
        explicit_decision_scope: bool,
    ) -> Result<Vec<&'problem CandidateSelectionItem>, CandidateSelectionRepairAssemblyError> {
        let mut items = Vec::with_capacity(scope_items.len());
        for item in scope_items {
            let Some(problem_item) = item_by_id.get(item.as_str()).copied() else {
                return if free_scope {
                    if explicit_decision_scope {
                        Err(CandidateSelectionRepairAssemblyError::MissingDecisionItem {
                            item: item.clone(),
                        })
                    } else {
                        Err(CandidateSelectionRepairAssemblyError::MissingFreeItem {
                            item: item.clone(),
                        })
                    }
                } else {
                    if explicit_decision_scope {
                        Err(
                            CandidateSelectionRepairAssemblyError::MissingFrozenDecisionItem {
                                item: item.clone(),
                            },
                        )
                    } else {
                        Err(CandidateSelectionRepairAssemblyError::MissingFrozenItem {
                            item: item.clone(),
                        })
                    }
                };
            };
            items.push(problem_item);
        }
        Ok(items)
    }

    fn frozen_assignment_for_scope(
        &self,
        item_by_id: &BTreeMap<&str, &CandidateSelectionItem>,
        frozen_entities: &[EntityId],
    ) -> Result<CandidateSelectionAssignment, CandidateSelectionRepairAssemblyError> {
        let frozen_items = Self::checked_scope_items(
            item_by_id,
            frozen_entities,
            false,
            self.frozen_decision_items.is_some(),
        )?;
        let mut frozen_assignment = CandidateSelectionAssignment::default();
        for problem_item in frozen_items {
            let item = &problem_item.id;
            let Some(candidate) = self.reference_assignment.get(item).cloned() else {
                return if self.frozen_decision_items.is_some() {
                    Err(
                        CandidateSelectionRepairAssemblyError::MissingFrozenDecisionAssignment {
                            item: item.clone(),
                        },
                    )
                } else {
                    Err(
                        CandidateSelectionRepairAssemblyError::MissingFrozenAssignment {
                            item: item.clone(),
                        },
                    )
                };
            };
            if !has_candidate(problem_item, &candidate) {
                return if self.frozen_decision_items.is_some() {
                    Err(
                        CandidateSelectionRepairAssemblyError::MissingFrozenDecisionCandidate {
                            item: item.clone(),
                            candidate,
                        },
                    )
                } else {
                    Err(
                        CandidateSelectionRepairAssemblyError::MissingFrozenCandidate {
                            item: item.clone(),
                            candidate,
                        },
                    )
                };
            }
            frozen_assignment.insert(item.clone(), candidate);
        }
        Ok(frozen_assignment)
    }

    fn frozen_conflict_pruning(
        &self,
        frozen_assignment: &CandidateSelectionAssignment,
    ) -> FrozenConflictPruning {
        let free_items: BTreeSet<_> = self.decision_items().iter().collect();
        let mut pruning = FrozenConflictPruning::new();
        for conflict in &self.problem.conflicts {
            if free_items.contains(&conflict.left.item)
                && frozen_assignment.selects(&conflict.right)
            {
                pruning.insert(conflict.left.clone(), conflict.right.clone());
            }
            if free_items.contains(&conflict.right.item)
                && frozen_assignment.selects(&conflict.left)
            {
                pruning.insert(conflict.right.clone(), conflict.left.clone());
            }
        }
        pruning
    }

    fn scoped_problem(
        &self,
        free_items: &[&CandidateSelectionItem],
        frozen_assignment: &CandidateSelectionAssignment,
        pruning: &FrozenConflictPruning,
    ) -> Result<CandidateSelectionProblem, CandidateSelectionRepairAssemblyError> {
        let free_item_ids: BTreeSet<_> = self.decision_items().iter().collect();
        let pruned_candidates = pruned_candidates_by_item(pruning);
        let mut items = Vec::with_capacity(free_items.len());
        for item in free_items {
            let candidates: Vec<_> = item
                .candidates
                .iter()
                .filter(|candidate| !is_pruned(&pruned_candidates, &item.id, &candidate.id))
                .cloned()
                .collect();
            if candidates.is_empty() {
                return if self.decision_items.is_some() {
                    Err(
                        CandidateSelectionRepairAssemblyError::EmptyDecisionCandidateSet {
                            item: item.id.clone(),
                        },
                    )
                } else {
                    Err(
                        CandidateSelectionRepairAssemblyError::EmptyFreeCandidateSet {
                            item: item.id.clone(),
                        },
                    )
                };
            }
            items.push(CandidateSelectionItem::new(item.id.clone(), candidates));
        }
        let conflicts = self
            .problem
            .conflicts
            .iter()
            .filter(|conflict| {
                free_item_ids.contains(&conflict.left.item)
                    && free_item_ids.contains(&conflict.right.item)
                    && !is_pruned(
                        &pruned_candidates,
                        &conflict.left.item,
                        &conflict.left.candidate,
                    )
                    && !is_pruned(
                        &pruned_candidates,
                        &conflict.right.item,
                        &conflict.right.candidate,
                    )
            })
            .cloned()
            .collect();
        let scoped_costs = scoped_costs(
            &self.problem,
            &free_item_ids,
            frozen_assignment,
            &pruned_candidates,
        );
        let mut problem = CandidateSelectionProblem {
            name: self.problem.name.clone(),
            items,
            conflicts,
            costs: Vec::new(),
            tuple_costs: Vec::new(),
        };
        scoped_costs.install_into(&mut problem);
        problem.validate()?;
        Ok(problem)
    }
}
