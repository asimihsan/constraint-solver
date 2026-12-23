// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://www.mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Fallible, exact-cardinality scoring over a legal variable domain.
//!
//! The scorer is only allowed to name variables and return a finite score for
//! each one. [`with_scored_variables`] owns domain enumeration, row
//! validation, tie-breaking, canonical membership order, and the short-lived
//! [`SelectedVariables`](super::SelectedVariables) view. A scorer cannot
//! shrink a requested destroy size or provide a fallback selection.

use crate::{DestroySize, EvaluatedState, Problem, VariableId};

use super::validation::{DomainPosition, DomainSlot};

use super::{LegalVariables, SelectedVariables};
mod execution;
pub use execution::with_scored_variables;
mod evidence;
pub use evidence::{
    ScoredAbstainedWork, ScoredFailedWork, ScoredRealizationDisposition, ScoredRealizationEvidence,
    ScoredRealizationWork, ScoredResolverWork, ScoredSelectedWork, ScoredSelectionFailure,
};
mod preflight;
pub use preflight::{ReadyScorer, ScorerPreflight, ScorerRuntimeIncompatibility};
mod resolution;

/// A keyed score returned for one legal variable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariableScoreRow {
    variable: VariableId,
    score: f64,
}

impl VariableScoreRow {
    /// Creates one score row. Non-finite values are rejected by the resolver.
    #[must_use]
    pub const fn new(variable: VariableId, score: f64) -> Self {
        Self { variable, score }
    }

    /// The variable named by this row.
    #[must_use]
    pub const fn variable(self) -> VariableId {
        self.variable
    }

    /// The model score for this variable.
    #[must_use]
    pub const fn score(self) -> f64 {
        self.score
    }
}

/// The closed result of one scorer invocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScorerInvocation<ProjectionWork, ScorerWork, AbstentionCause, Failure> {
    /// A complete set of finite keyed rows.
    Scores {
        /// Projection work spent preparing the root-derived input.
        projection: ProjectionWork,
        /// Scorer work spent producing the rows.
        scorer: ScorerWork,
    },
    /// The scorer deliberately declined this invocation after executing.
    Abstained {
        /// Typed reason for the deliberate abstention.
        cause: AbstentionCause,
        /// Projection work spent preparing the root-derived input.
        projection: ProjectionWork,
        /// Scorer work spent before abstaining.
        scorer: ScorerWork,
    },
    /// The scorer executed and failed.
    Failed {
        /// Typed scorer error.
        error: Failure,
        /// Projection work spent preparing the root-derived input.
        projection: ProjectionWork,
        /// Scorer work spent before failure.
        scorer: ScorerWork,
    },
}

/// State-bound operands supplied to one scorer invocation.
#[derive(Clone, Copy)]
pub struct ScoringContext<'state, 'domain, P: Problem> {
    problem: &'state P,
    current: &'state EvaluatedState<P>,
    legal: LegalVariables<'domain>,
    destroy: DestroySize,
}

impl<'state, 'domain, P: Problem> ScoringContext<'state, 'domain, P> {
    const fn new(
        problem: &'state P,
        current: &'state EvaluatedState<P>,
        legal: LegalVariables<'domain>,
        destroy: DestroySize,
    ) -> Self {
        Self {
            problem,
            current,
            legal,
            destroy,
        }
    }

    /// Problem whose domain is being scored.
    #[must_use]
    pub const fn problem(self) -> &'state P {
        self.problem
    }

    /// Exact evaluated root whose domain is being scored.
    #[must_use]
    pub const fn current(self) -> &'state EvaluatedState<P> {
        self.current
    }

    /// Complete ordered legal-variable authority.
    #[must_use]
    pub const fn legal(self) -> LegalVariables<'domain> {
        self.legal
    }

    /// Requested exact destroy cardinality.
    #[must_use]
    pub const fn destroy(self) -> DestroySize {
        self.destroy
    }
}

/// Typed malformed-score or resolution failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScoredSelectionError {
    /// The scorer returned fewer rows than the legal domain requires.
    MissingRows {
        /// Number of rows required by the legal domain.
        expected: usize,
        /// Number of rows returned by the scorer.
        actual: usize,
    },
    /// The scorer returned more rows than the legal domain allows.
    ExtraRows {
        /// Number of rows required by the legal domain.
        expected: usize,
        /// Number of rows returned by the scorer.
        actual: usize,
    },
    /// More than one row names the same variable.
    DuplicateScore {
        /// Repeated variable.
        variable: VariableId,
        /// First row position.
        first_position: usize,
        /// Repeated row position.
        duplicate_position: usize,
    },
    /// A row names a variable outside the current state vocabulary.
    StaleScore {
        /// Stale variable identifier.
        variable: VariableId,
        /// Row position.
        position: usize,
        /// Current vocabulary bound.
        bound: usize,
    },
    /// A row names an in-range but illegal variable.
    IllegalScore {
        /// Illegal variable identifier.
        variable: VariableId,
        /// Row position.
        position: usize,
    },
    /// A row contains a NaN or infinity.
    NonFiniteScore {
        /// Variable named by the malformed row.
        variable: VariableId,
        /// Row position.
        position: usize,
        /// Exact IEEE-754 operand bits retained for diagnostics.
        score_bits: u64,
        /// Closed non-finite classification.
        class: NonFiniteScoreClass,
    },
}

/// Typed precondition when an exact-k root cannot be admitted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LegalDomainTooSmall {
    /// Number of variables in the legal domain.
    pub legal_count: usize,
    /// Requested exact destroy size.
    pub requested: usize,
}

/// Closed classification for a malformed non-finite score.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NonFiniteScoreClass {
    /// A not-a-number value.
    Nan,
    /// Positive infinity.
    PositiveInfinity,
    /// Negative infinity.
    NegativeInfinity,
}

/// Reusable buffers for one scorer and exact-`k` resolver.
#[derive(Clone, Debug)]
pub struct ScoredSelectionWorkspace<S = ()> {
    scorer: S,
    legal: Vec<VariableId>,
    domain_slots: Vec<DomainSlot>,
    sorted_legal: Vec<DomainPosition>,
    rows: Vec<VariableScoreRow>,
    resolver: ScoredResolutionWorkspace,
}

#[derive(Clone, Debug, Default)]
struct ScoredResolutionWorkspace {
    row_positions: Vec<usize>,
    ranked_positions: Vec<usize>,
    selected: Vec<VariableId>,
}

struct ScoredResolutionFailure {
    error: ScoredSelectionError,
    work: ScoredResolverWork,
}

impl<S> ScoredSelectionWorkspace<S> {
    /// Creates an empty reusable scored-selection workspace.
    #[must_use]
    pub const fn new(scorer: S) -> Self {
        Self {
            scorer,
            legal: Vec::new(),
            domain_slots: Vec::new(),
            sorted_legal: Vec::new(),
            rows: Vec::new(),
            resolver: ScoredResolutionWorkspace {
                row_positions: Vec::new(),
                ranked_positions: Vec::new(),
                selected: Vec::new(),
            },
        }
    }

    /// Borrows the scorer-owned workspace.
    pub const fn scorer_workspace_mut(&mut self) -> &mut S {
        &mut self.scorer
    }
}

impl<S: Default> Default for ScoredSelectionWorkspace<S> {
    fn default() -> Self {
        Self::new(S::default())
    }
}

/// A selected, abstained, or failed scored realization decision.
pub enum ScoredSelectionOutcome<
    'selection,
    P: Problem,
    ProjectionWork,
    ScorerWork,
    AbstentionCause,
    Failure,
> {
    /// Scores resolved to exactly `k` canonical variables.
    Selected {
        /// Validated state-bound selection in legal-domain order.
        selection: SelectedVariables<'selection, P>,
        /// Complete finite rows retained as scorer evidence.
        scores: &'selection [VariableScoreRow],
        /// Disposition-free scored-realization work.
        work: ScoredSelectedWork<ProjectionWork, ScorerWork, ScoredResolverWork>,
    },
    /// Deliberate scorer abstention; no fallback was attempted.
    Abstained {
        /// Solver-minted work and exact abstention cause.
        work: ScoredAbstainedWork<ProjectionWork, ScorerWork, ScoredResolverWork, AbstentionCause>,
    },
    /// Scorer or score validation failure; no fallback was attempted.
    Failed {
        /// Solver-minted work and exact scorer or row-validation failure.
        work: ScoredFailedWork<ProjectionWork, ScorerWork, ScoredResolverWork, Failure>,
    },
    /// Exact cardinality could not be admitted, so the scorer was not called.
    DomainTooSmall {
        /// Exact root cardinality precondition.
        cause: LegalDomainTooSmall,
    },
}

/// A model-neutral scoring companion to [`crate::SelectFreed`].
///
/// It consumes the same [`LegalVariables`] authority as legacy selectors, but
/// retains fallible invocation and work evidence instead of mutating an
/// at-most-`k` output. Scoring policy and runtime dependencies remain in the
/// caller; the kernel owns exact-cardinality resolution.
pub trait ScoreFreed<P: Problem>: Sized {
    /// Run-local scorer scratch state.
    type Workspace: Default;
    /// Work used projecting root-derived scorer input.
    type ProjectionWork;
    /// Work used invoking the scorer.
    type ScorerWork;
    /// Deliberate abstention cause.
    type AbstentionCause;
    /// Scorer failure.
    type Failure;

    /// Scores the complete legal domain exactly once, appending rows to the
    /// supplied reusable buffer. Root projection and feature validation also
    /// happen exactly once inside this call.
    fn score(
        &self,
        context: ScoringContext<'_, '_, P>,
        workspace: &mut Self::Workspace,
        rows: &mut Vec<VariableScoreRow>,
    ) -> ScorerInvocationFor<Self, P>;
}

/// Invocation result produced by scorer `S` for problem `P`.
pub type ScorerInvocationFor<S, P> = ScorerInvocation<
    <S as ScoreFreed<P>>::ProjectionWork,
    <S as ScoreFreed<P>>::ScorerWork,
    <S as ScoreFreed<P>>::AbstentionCause,
    <S as ScoreFreed<P>>::Failure,
>;

#[cfg(test)]
mod tests;
