// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Declared constraint-satisfaction problems: the user states variables,
//! finite domains, and constraints; the library owns evaluation, repair,
//! and the solve entry.
//!
//! A constraint is a scope and a test — Russell & Norvig, *Artificial
//! Intelligence: A Modern Approach* (4th ed.), §5.1 — with no modeling
//! language and no propagation: this layer takes the *formulation* and
//! searches complete assignments by local search (§5.4), leaving
//! systematic solving to dedicated solvers. States are **total
//! assignments** (`Vec<V>`, one value per variable), never partial.
//!
//! Evaluation derives everything from the declarations: each violated
//! constraint becomes a [`Conflict`] over its scope, and the score's
//! violation count is the conflict count by construction
//! ([`ConflictEvaluation`]). A **variable-to-incident-constraints index**
//! is built once at declaration time, because the min-conflicts hot path
//! probes `|domain| x incident constraints` per repaired variable and
//! must not rescan every constraint per probe.
//!
//! Soft objectives enter through one seam:
//! [`CspProblem::soft_objective`] converts a hard-constraints-only
//! problem into a quality-bearing one (`CspProblem<V, Q>`), whose
//! declared quality is computed from the total assignment and decides
//! only among equally feasible states ([`FeasibilityFirstScore`]'s
//! order). The quality commitment is a type, not a runtime mode: a
//! problem without a declared objective *is* `CspProblem<V, NoQuality>`,
//! and a quality-bearing one cannot be constructed without its
//! objective.
//!
//! [`FeasibilityFirstScore`]: constraint_solver_model::FeasibilityFirstScore

use deterministic_rng::{DeterministicRng, ReproducibleRng as _};

use crate::conflict::VariableId;
use crate::lns::DestroySize;
use crate::search::NoQuality;

mod min_conflicts_contract;
mod search_contract;

pub use search_contract::{
    DeclaredEvaluationAllowance, DeclaredEvaluationWork, DeclaredFinalValidationError,
    DeclaredRealizationError, DeclaredValidationAllowance, DeclaredValidationWork,
    DeclaredWorkAccountingError, DeclaredWorkSpec,
};

/// A constraint's test: given the values of its scope, in scope order,
/// is the constraint satisfied?
type ConstraintTest<V> = Box<dyn Fn(&[V]) -> bool + Send + Sync>;

/// A declared soft objective: the quality of a total assignment.
type SoftObjective<V, Q> = Box<dyn Fn(&[V]) -> Q + Send + Sync>;

struct DeclaredConstraint<V> {
    scope: Box<[VariableId]>,
    test: ConstraintTest<V>,
}

/// Readable finite-domain inventory, excluding executable constraint code.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeclaredInventory<V> {
    /// Variable domains in declaration order.
    pub domains: Vec<Vec<V>>,
    /// Constraint scopes in declaration order.
    pub constraint_scopes: Vec<Vec<VariableId>>,
}

/// One sealed declared-problem destroy action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeclaredAction {
    /// Number of variables this action may free.
    pub destroy: DestroySize,
}

/// Readable assignments made while constructing a candidate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeclaredCandidate<V> {
    /// Changed assignments in authoritative repair order.
    pub assignments: Vec<(VariableId, V)>,
}

/// A declared finite-domain problem: variables with finite value menus,
/// constraints as scope-plus-test, and optionally a declared soft
/// objective deciding among equally feasible states.
///
/// Build one with [`CspProblem::new`], [`CspProblem::variables`], and
/// [`CspProblem::constraint`]; declare a quality with
/// [`CspProblem::soft_objective`]. Drive an advanced composition through
/// [`crate::Engine`] directly, or use the companion configuration crate's
/// declared facade when its named selector, retention, stopping, and work
/// policies fit. A quality-bearing run should ordinarily keep improving after
/// feasibility unless its configuration explicitly chooses first-feasible
/// termination. The type
/// implements [`Problem`] with a conflict-bearing evaluation, so every
/// conflict-directed strategy applies to it unchanged.
pub struct CspProblem<V, Q = NoQuality> {
    inventory: DeclaredInventory<V>,
    constraints: Vec<DeclaredConstraint<V>>,
    /// `incident[slot]` = indices of the constraints whose scope names
    /// that variable. Built as constraints are declared — the
    /// min-conflicts probe reads it instead of rescanning every
    /// constraint.
    incident: Vec<Vec<usize>>,
    soft: SoftObjective<V, Q>,
}

/// The construction surface: everything that builds or grows a problem
/// lives on the objective-less type, so a quality-bearing problem is
/// sealed — its declaration is complete before the objective commits to
/// it. (`new` also cannot live on the quality-generic block without
/// leaving the quality parameter uninferable at call sites.)
impl<V: Copy + Eq> CspProblem<V, NoQuality> {
    /// An empty problem: no variables, no constraints, no objective.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inventory: DeclaredInventory {
                domains: Vec::new(),
                constraint_scopes: Vec::new(),
            },
            constraints: Vec::new(),
            incident: Vec::new(),
            soft: Box::new(|_| NoQuality),
        }
    }

    /// Declares the soft objective: the quality of a total assignment,
    /// consulted only among equally feasible states (feasibility always
    /// dominates — the declared field order of a lexicographic quality
    /// type carries any further preference structure).
    ///
    /// The conversion consumes the problem: quality-bearing and
    /// hard-only problems are different types, an objective can be
    /// declared exactly once, and a `CspProblem<V, Q>` with a
    /// non-trivial quality cannot exist without its objective. The
    /// conversion also seals the declaration — variables and constraints
    /// can only be declared *before* it, so the objective is always a
    /// function of the final variable set (declaring afterwards would
    /// hand the closure states longer than it was written for).
    ///
    /// The closure must be a pure, deterministic function of the
    /// assignment — the determinism and replay laws assume it — and
    /// `Q`'s `Ord` must be a total order consistent with its `Eq`.
    #[must_use]
    pub fn soft_objective<Q: Copy + Ord>(
        self,
        soft: impl Fn(&[V]) -> Q + Send + Sync + 'static,
    ) -> CspProblem<V, Q> {
        CspProblem {
            inventory: self.inventory,
            constraints: self.constraints,
            incident: self.incident,
            soft: Box::new(soft),
        }
    }

    /// Declares `count` variables sharing one finite domain, returning
    /// their ids in declaration order. Declaring zero variables is
    /// allowed and ignores the domain — the empty instance is
    /// representable.
    ///
    /// # Panics
    ///
    /// Panics when at least one variable is declared over an empty
    /// domain (a variable with no assignable value makes every total
    /// assignment unconstructible), when the domain repeats a value (a
    /// duplicate would silently double that value's weight in the
    /// documented-uniform draws), and when the variable count would
    /// leave the dense id range.
    #[expect(
        clippy::expect_used,
        reason = "declaration-time contract breaches fail loudly at the \
                  declaring site, never as a mid-search surprise"
    )]
    pub fn variables(&mut self, count: u32, domain: Vec<V>) -> Vec<VariableId> {
        assert!(
            count == 0 || !domain.is_empty(),
            "a variable needs at least one assignable value"
        );
        for (position, value) in domain.iter().enumerate() {
            assert!(
                !domain[..position].contains(value),
                "a domain must hold distinct values"
            );
        }
        let first =
            u32::try_from(self.inventory.domains.len()).expect("variable ids stay dense u32");
        let last = first
            .checked_add(count)
            .expect("variable ids stay dense u32");
        let ids: Vec<VariableId> = (first..last).map(VariableId).collect();
        for _each in 0..count {
            self.inventory.domains.push(domain.clone());
            self.incident.push(Vec::new());
        }
        ids
    }

    /// Declares one constraint over `scope`, satisfied when `test`
    /// returns true for the scope's values (in scope order).
    ///
    /// # Panics
    ///
    /// Panics when the scope is empty, names an undeclared variable, or
    /// repeats a variable — a scope is a set over declared variables,
    /// and a malformed one is a declaration error, not a search state.
    pub fn constraint(
        &mut self,
        scope: Vec<VariableId>,
        test: impl Fn(&[V]) -> bool + Send + Sync + 'static,
    ) {
        assert!(!scope.is_empty(), "a constraint needs a non-empty scope");
        for (position, variable) in scope.iter().enumerate() {
            assert!(
                self.slot(*variable).is_some(),
                "a constraint scope must name declared variables"
            );
            assert!(
                !scope[..position].contains(variable),
                "a constraint scope must name distinct variables"
            );
        }
        let index = self.constraints.len();
        for variable in &scope {
            if let Some(slot) = self.slot(*variable) {
                self.incident[slot].push(index);
            }
        }
        self.constraints.push(DeclaredConstraint {
            scope: scope.clone().into_boxed_slice(),
            test: Box::new(test),
        });
        self.inventory.constraint_scopes.push(scope);
    }
}

impl<V: Copy + Eq, Q> CspProblem<V, Q> {
    /// The number of declared variables.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "the variables() constructor keeps the count inside u32"
    )]
    pub fn variable_count(&self) -> u32 {
        u32::try_from(self.inventory.domains.len()).expect("the declaration kept ids dense u32")
    }

    /// The finite domain of one declared variable.
    #[must_use]
    pub fn domain(&self, variable: VariableId) -> &[V] {
        self.slot(variable)
            .and_then(|slot| self.inventory.domains.get(slot))
            .map_or(&[], Vec::as_slice)
    }

    /// A uniformly random total assignment drawn from the domains.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "domains are non-empty by declaration, so a draw always lands"
    )]
    pub fn random_assignment(&self, rng: &mut DeterministicRng) -> Vec<V> {
        self.inventory
            .domains
            .iter()
            .map(|domain| {
                let index = rng
                    .choose_index(domain.len())
                    .expect("declared domains are never empty");
                domain[index]
            })
            .collect()
    }

    /// Whether one constraint holds on `state`. `values` is a reusable
    /// scratch buffer for gathering the scope's (non-contiguous) values:
    /// the min-conflicts probe calls this per candidate value per
    /// incident constraint, and a fresh allocation per probe would
    /// dominate the repair's cost.
    fn satisfied(
        &self,
        constraint: &DeclaredConstraint<V>,
        state: &[V],
        values: &mut Vec<V>,
    ) -> bool {
        values.clear();
        values.extend(constraint.scope.iter().filter_map(|variable| {
            let slot = self.slot(*variable)?;
            state.get(slot).copied()
        }));
        (constraint.test)(values)
    }

    /// How many constraints incident to `slot` are violated on `state` —
    /// the min-conflicts probe. Counting, not boolean: the repair ranks
    /// candidate values by this count, and only constraints touching the
    /// probed variable can change when only that variable changes.
    /// `scratch` is the scope-value buffer threaded through
    /// [`Self::satisfied`].
    pub(crate) fn incident_violations(
        &self,
        state: &[V],
        slot: usize,
        scratch: &mut Vec<V>,
    ) -> u32 {
        let incident = self.incident.get(slot).map_or(&[][..], Vec::as_slice);
        let violated = incident
            .iter()
            .filter_map(|index| self.constraints.get(*index))
            .filter(|constraint| !self.satisfied(constraint, state, scratch))
            .count();
        u32::try_from(violated).unwrap_or(u32::MAX)
    }

    pub(crate) fn slot(&self, variable: VariableId) -> Option<usize> {
        variable.slot_within(self.inventory.domains.len())
    }
}

impl<V: Copy + Eq> Default for CspProblem<V, NoQuality> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V: Copy + Eq, Q: Copy + Ord> crate::related::RelatedVariables for CspProblem<V, Q> {
    /// Appends one relationship per incident constraint and other scope member,
    /// in constraint-declaration then scope order. Repeated neighbours are not
    /// collapsed: separate constraints are separate structural contributions.
    fn related(&self, variable: VariableId, out: &mut Vec<(VariableId, u32)>) {
        let Some(slot) = self.slot(variable) else {
            return;
        };
        let Some(incident) = self.incident.get(slot) else {
            return;
        };
        for index in incident {
            let Some(constraint) = self.constraints.get(*index) else {
                continue;
            };
            let arity = u32::try_from(constraint.scope.len()).unwrap_or(u32::MAX);
            out.extend(
                constraint
                    .scope
                    .iter()
                    .copied()
                    .filter(|other| *other != variable)
                    .map(|other| (other, arity)),
            );
        }
    }
}

impl<V: Copy + Eq, Q: Copy + Ord> crate::lns::DestroyActionProblem for CspProblem<V, Q> {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        action.destroy
    }
}
