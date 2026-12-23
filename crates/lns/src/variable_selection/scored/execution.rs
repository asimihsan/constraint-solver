// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://www.mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use crate::{DestroySize, EvaluatedState};

use super::super::VariableSelectionDomain;
use super::super::validation::validate_domain;
use super::resolution::resolve_scores;
use super::{
    LegalDomainTooSmall, ReadyScorer, ScoreFreed, ScoredAbstainedWork, ScoredFailedWork,
    ScoredRealizationWork, ScoredResolverWork, ScoredSelectedWork, ScoredSelectionFailure,
    ScoredSelectionOutcome, ScoredSelectionWorkspace, ScorerInvocation, ScoringContext,
};

/// Scores, validates, resolves, and consumes one exact-k selection.
pub fn with_scored_variables<P, S, T>(
    problem: &P,
    current: &EvaluatedState<P>,
    scorer: &ReadyScorer<S>,
    destroy: DestroySize,
    workspace: &mut ScoredSelectionWorkspace<S::Workspace>,
    consume: impl for<'selection> FnOnce(
        ScoredSelectionOutcome<
            'selection,
            P,
            S::ProjectionWork,
            S::ScorerWork,
            S::AbstentionCause,
            S::Failure,
        >,
    ) -> T,
) -> T
where
    P: VariableSelectionDomain,
    S: ScoreFreed<P>,
{
    workspace.legal.clear();
    workspace.domain_slots.clear();
    workspace.sorted_legal.clear();
    workspace.rows.clear();

    let bound = problem.legal_variables(current, &mut workspace.legal);
    let validation = validate_domain(
        &workspace.legal,
        bound,
        &mut workspace.domain_slots,
        &mut workspace.sorted_legal,
    );
    let legal = validation.legal_variables(&workspace.legal);
    if legal.len() < destroy.get() {
        return consume(ScoredSelectionOutcome::DomainTooSmall {
            cause: LegalDomainTooSmall {
                legal_count: legal.len(),
                requested: destroy.get(),
            },
        });
    }

    let invocation = scorer.get().score(
        ScoringContext::new(problem, current, legal, destroy),
        &mut workspace.scorer,
        &mut workspace.rows,
    );
    match invocation {
        ScorerInvocation::Abstained {
            projection,
            scorer: scorer_work,
            cause,
        } => consume(ScoredSelectionOutcome::Abstained {
            work: ScoredAbstainedWork::new(
                ScoredRealizationWork {
                    projection,
                    scorer: scorer_work,
                    resolver: ScoredResolverWork::default(),
                },
                cause,
            ),
        }),
        ScorerInvocation::Failed {
            projection,
            scorer: scorer_work,
            error,
        } => {
            let failure = ScoredSelectionFailure::Scorer(error);
            consume(ScoredSelectionOutcome::Failed {
                work: ScoredFailedWork::new(
                    ScoredRealizationWork {
                        projection,
                        scorer: scorer_work,
                        resolver: ScoredResolverWork::default(),
                    },
                    failure,
                ),
            })
        }
        ScorerInvocation::Scores {
            projection,
            scorer: scorer_work,
        } => {
            let result = resolve_scores(
                legal,
                destroy,
                bound,
                &workspace.rows,
                &mut workspace.resolver,
            );
            let resolver_work = match result {
                Ok(work) => work,
                Err(resolution_failure) => {
                    let failure = ScoredSelectionFailure::InvalidScores(resolution_failure.error);
                    return consume(ScoredSelectionOutcome::Failed {
                        work: ScoredFailedWork::new(
                            ScoredRealizationWork {
                                projection,
                                scorer: scorer_work,
                                resolver: resolution_failure.work,
                            },
                            failure,
                        ),
                    });
                }
            };
            let exact = &workspace.resolver.selected;
            assert_eq!(exact.len(), destroy.get(), "scored resolver lost exact-k");
            consume(ScoredSelectionOutcome::Selected {
                selection: super::super::SelectedVariables::from_scored_resolution(
                    current, exact, bound,
                ),
                scores: &workspace.rows,
                work: ScoredSelectedWork::new(ScoredRealizationWork {
                    projection,
                    scorer: scorer_work,
                    resolver: resolver_work,
                }),
            })
        }
    }
}
