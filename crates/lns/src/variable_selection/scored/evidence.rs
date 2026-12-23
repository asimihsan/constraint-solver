// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Typed scored-realization work and disposition evidence.

use super::ScoredSelectionError;

/// Fixed resolver work retained alongside projection and scorer work.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ScoredResolverWork {
    /// Number of rows inspected before a failure or completion.
    pub inspected_rows: usize,
    /// Number of legal rows ranked.
    pub ranked_rows: usize,
    /// Number of variables retained in the exact-k set.
    pub selected_variables: usize,
}

/// Disposition-free work from one scored realization.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScoredRealizationWork<ProjectionWork, ScorerWork, ResolverWork> {
    /// Work used to project the root into scorer input.
    pub projection: ProjectionWork,
    /// Work used by scorer invocation.
    pub scorer: ScorerWork,
    /// Work used to resolve and validate exact membership.
    pub resolver: ResolverWork,
}

impl<ProjectionWork, ScorerWork, ResolverWork>
    ScoredRealizationWork<ProjectionWork, ScorerWork, ResolverWork>
{
    /// Converts each work subcount without adding a disposition.
    pub fn map<NewProjection, NewScorer, NewResolver>(
        self,
        projection: impl FnOnce(ProjectionWork) -> NewProjection,
        scorer: impl FnOnce(ScorerWork) -> NewScorer,
        resolver: impl FnOnce(ResolverWork) -> NewResolver,
    ) -> ScoredRealizationWork<NewProjection, NewScorer, NewResolver> {
        ScoredRealizationWork {
            projection: projection(self.projection),
            scorer: scorer(self.scorer),
            resolver: resolver(self.resolver),
        }
    }
}

/// Solver-minted work capability for an exact-k selection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScoredSelectedWork<ProjectionWork, ScorerWork, ResolverWork>(
    ScoredRealizationWork<ProjectionWork, ScorerWork, ResolverWork>,
);

impl<ProjectionWork, ScorerWork, ResolverWork>
    ScoredSelectedWork<ProjectionWork, ScorerWork, ResolverWork>
{
    pub(super) const fn new(
        work: ScoredRealizationWork<ProjectionWork, ScorerWork, ResolverWork>,
    ) -> Self {
        Self(work)
    }

    /// Borrows the independently accounted work subcounts.
    #[must_use]
    pub const fn work(&self) -> &ScoredRealizationWork<ProjectionWork, ScorerWork, ResolverWork> {
        &self.0
    }

    /// Closes this solver-minted capability as selected evidence.
    #[must_use]
    pub fn into_evidence<Cause, Failure>(
        self,
    ) -> ScoredRealizationEvidence<ProjectionWork, ScorerWork, ResolverWork, Cause, Failure> {
        ScoredRealizationEvidence {
            work: self.0,
            disposition: ScoredRealizationDisposition::Selected,
        }
    }
}

/// Solver-minted work and cause for a deliberate abstention.
///
/// ```compile_fail
/// use constraint_solver_lns::ScoredAbstainedWork;
/// fn cannot_relabel<P, S, R, C>(work: ScoredAbstainedWork<P, S, R, C>) {
///     let _selected = work.selected();
/// }
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScoredAbstainedWork<ProjectionWork, ScorerWork, ResolverWork, Cause> {
    work: ScoredRealizationWork<ProjectionWork, ScorerWork, ResolverWork>,
    cause: Cause,
}

impl<ProjectionWork, ScorerWork, ResolverWork, Cause>
    ScoredAbstainedWork<ProjectionWork, ScorerWork, ResolverWork, Cause>
{
    pub(super) const fn new(
        work: ScoredRealizationWork<ProjectionWork, ScorerWork, ResolverWork>,
        cause: Cause,
    ) -> Self {
        Self { work, cause }
    }

    /// Borrows the independently accounted work subcounts.
    #[must_use]
    pub const fn work(&self) -> &ScoredRealizationWork<ProjectionWork, ScorerWork, ResolverWork> {
        &self.work
    }

    /// Borrows the exact deliberate-abstention cause.
    #[must_use]
    pub const fn cause(&self) -> &Cause {
        &self.cause
    }

    /// Closes this solver-minted capability as abstention evidence.
    #[must_use]
    pub fn into_evidence<Failure>(
        self,
    ) -> ScoredRealizationEvidence<ProjectionWork, ScorerWork, ResolverWork, Cause, Failure> {
        ScoredRealizationEvidence {
            work: self.work,
            disposition: ScoredRealizationDisposition::Abstained(self.cause),
        }
    }
}

/// Solver-minted work and operands for an invocation or row failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScoredFailedWork<ProjectionWork, ScorerWork, ResolverWork, Failure> {
    work: ScoredRealizationWork<ProjectionWork, ScorerWork, ResolverWork>,
    failure: ScoredSelectionFailure<Failure>,
}

impl<ProjectionWork, ScorerWork, ResolverWork, Failure>
    ScoredFailedWork<ProjectionWork, ScorerWork, ResolverWork, Failure>
{
    pub(super) const fn new(
        work: ScoredRealizationWork<ProjectionWork, ScorerWork, ResolverWork>,
        failure: ScoredSelectionFailure<Failure>,
    ) -> Self {
        Self { work, failure }
    }

    /// Borrows the independently accounted work subcounts.
    #[must_use]
    pub const fn work(&self) -> &ScoredRealizationWork<ProjectionWork, ScorerWork, ResolverWork> {
        &self.work
    }

    /// Borrows the exact invocation or malformed-row failure.
    #[must_use]
    pub const fn failure(&self) -> &ScoredSelectionFailure<Failure> {
        &self.failure
    }

    /// Closes this solver-minted capability as failure evidence.
    #[must_use]
    pub fn into_evidence<Cause>(
        self,
    ) -> ScoredRealizationEvidence<ProjectionWork, ScorerWork, ResolverWork, Cause, Failure> {
        ScoredRealizationEvidence {
            work: self.work,
            disposition: ScoredRealizationDisposition::Failed(self.failure),
        }
    }
}

/// Closed score failure, separating scorer failure from malformed rows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScoredSelectionFailure<Failure> {
    /// The scorer itself failed.
    Scorer(Failure),
    /// The scorer returned malformed or non-exact rows.
    InvalidScores(ScoredSelectionError),
}

/// A typed realization evidence envelope with separate work subcounts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScoredRealizationEvidence<ProjectionWork, ScorerWork, ResolverWork, Cause, Failure> {
    work: ScoredRealizationWork<ProjectionWork, ScorerWork, ResolverWork>,
    disposition: ScoredRealizationDisposition<Cause, Failure>,
}

impl<ProjectionWork, ScorerWork, ResolverWork, Cause, Failure>
    ScoredRealizationEvidence<ProjectionWork, ScorerWork, ResolverWork, Cause, Failure>
{
    /// Borrows the independently accounted work subcounts.
    #[must_use]
    pub const fn work(&self) -> &ScoredRealizationWork<ProjectionWork, ScorerWork, ResolverWork> {
        &self.work
    }

    /// Borrows the closed disposition and exact operands.
    #[must_use]
    pub const fn disposition(&self) -> &ScoredRealizationDisposition<Cause, Failure> {
        &self.disposition
    }

    /// Converts each work subcount while preserving the closed disposition.
    pub fn map_work<NewProjection, NewScorer, NewResolver>(
        self,
        projection: impl FnOnce(ProjectionWork) -> NewProjection,
        scorer: impl FnOnce(ScorerWork) -> NewScorer,
        resolver: impl FnOnce(ResolverWork) -> NewResolver,
    ) -> ScoredRealizationEvidence<NewProjection, NewScorer, NewResolver, Cause, Failure> {
        ScoredRealizationEvidence {
            work: self.work.map(projection, scorer, resolver),
            disposition: self.disposition,
        }
    }
}

/// Closed scorer disposition retained by the scored-realization envelope.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScoredRealizationDisposition<Cause, Failure> {
    /// Exact-k selection is available to the repair phase.
    Selected,
    /// Scorer deliberately abstained.
    Abstained(Cause),
    /// Scorer or row validation failed.
    Failed(ScoredSelectionFailure<Failure>),
}
