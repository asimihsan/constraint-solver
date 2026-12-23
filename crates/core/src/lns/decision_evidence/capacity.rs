// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Whole-run decision-record and searchable-visit capacity preflight.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{LnsOptions, ProposalRealizationBound};

/// Selector contract required by the validated-config evidence frontdoor.
pub trait DecisionEvidenceBoundedSelector<P: ?Sized>: crate::NeighborhoodSelector<P> {
    /// Returns a checked inclusive bound without advancing selector state.
    fn decision_evidence_proposal_bound(
        &self,
        options: &LnsOptions,
    ) -> Result<ProposalRealizationBound, crate::ProposalRealizationBoundError>;

    /// Projects the exact configured operator actions without RNG or mutation.
    #[doc(hidden)]
    fn predecision_operator_actions(&self) -> Option<Vec<crate::LnsOperatorAction>> {
        None
    }

    /// Selects while invoking a fallible hook after each exact choice and
    /// before the corresponding child selector.
    #[doc(hidden)]
    #[expect(
        clippy::type_complexity,
        reason = "the hidden callback keeps the exact pre-choice occurrence explicit"
    )]
    fn select_with_predecision_evidence(
        &mut self,
        _problem: &P,
        _iteration: u64,
        _seed: u64,
        _eligibility: Vec<crate::OperatorEligibility>,
        _hook: &mut dyn FnMut(
            &P,
            &crate::LnsOperatorAction,
            &crate::OperatorSelectionVisitOccurrence,
        ) -> Result<(), crate::LnsRunError>,
    ) -> Result<crate::OperatorSelectionAttemptResult, crate::LnsRunError> {
        Err(crate::OperatorSelectionTranscriptError::ExactTranscriptUnavailable.into())
    }

    /// Selects one neighborhood while retaining every exact child invocation.
    ///
    /// The default rejects the evidence front door before it can call the
    /// legacy selector and therefore before any selector-owned or domain
    /// mutation. Custom evidence selectors must override this method rather
    /// than fabricate a canonical action from a returned neighborhood.
    fn select_with_decision_evidence(
        &mut self,
        _problem: &P,
        _iteration: u64,
        _seed: u64,
    ) -> Result<crate::OperatorSelectionAttemptResult, crate::OperatorSelectionTranscriptError>
    {
        Err(crate::OperatorSelectionTranscriptError::ExactTranscriptUnavailable)
    }

    /// Sweeps a portfolio while retaining exact invoked-slot order.
    ///
    /// As with [`Self::select_with_decision_evidence`], unsupported custom
    /// selectors fail without falling back to the mutation-capable legacy
    /// sweep method.
    fn exploration_sweep_with_decision_evidence(
        &mut self,
        _problem: &P,
        _iteration: u64,
        _seed: u64,
        _rounds: u64,
    ) -> Result<crate::OperatorSelectionSweepResult, crate::OperatorSelectionTranscriptError> {
        Err(crate::OperatorSelectionTranscriptError::ExactTranscriptUnavailable)
    }
}

impl<P> DecisionEvidenceBoundedSelector<P> for crate::LnsOperatorSelector<P> {
    fn decision_evidence_proposal_bound(
        &self,
        options: &LnsOptions,
    ) -> Result<ProposalRealizationBound, crate::ProposalRealizationBoundError> {
        self.proposal_realization_bound(options)
    }

    fn predecision_operator_actions(&self) -> Option<Vec<crate::LnsOperatorAction>> {
        Some(self.configured_predecision_actions())
    }

    fn select_with_predecision_evidence(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
        eligibility: Vec<crate::OperatorEligibility>,
        hook: &mut dyn FnMut(
            &P,
            &crate::LnsOperatorAction,
            &crate::OperatorSelectionVisitOccurrence,
        ) -> Result<(), crate::LnsRunError>,
    ) -> Result<crate::OperatorSelectionAttemptResult, crate::LnsRunError> {
        self.select_with_predecision_hook(problem, iteration, seed, eligibility, hook)
    }

    fn select_with_decision_evidence(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
    ) -> Result<crate::OperatorSelectionAttemptResult, crate::OperatorSelectionTranscriptError>
    {
        self.select_with_transcript(problem, iteration, seed)
    }

    fn exploration_sweep_with_decision_evidence(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
        rounds: u64,
    ) -> Result<crate::OperatorSelectionSweepResult, crate::OperatorSelectionTranscriptError> {
        self.exploration_sweep_with_transcript(problem, iteration, seed, rounds)
    }
}

/// Checked capacity admitted before any solve-side effect.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsDecisionEvidenceCapacity {
    /// Maximum canonical records, including run start and terminal closure.
    pub max_records: u64,
    /// Maximum searchable visits, including visit zero.
    pub max_visits: u64,
}

impl LnsDecisionEvidenceCapacity {
    /// Computes the whole-run admission bound without advancing selector or domain state.
    pub fn for_run<P, S>(
        selector: &S,
        options: &LnsOptions,
    ) -> Result<Self, LnsDecisionEvidenceCapacityError>
    where
        P: ?Sized,
        S: DecisionEvidenceBoundedSelector<P>,
    {
        preflight::<P, S>(selector, options)
    }

    /// Computes the ordinary online bound including ordinary predecision records.
    #[doc(hidden)]
    pub fn for_run_with_predecision<P, S>(
        selector: &S,
        options: &LnsOptions,
    ) -> Result<Self, LnsDecisionEvidenceCapacityError>
    where
        P: ?Sized,
        S: DecisionEvidenceBoundedSelector<P>,
    {
        preflight_with_predecision::<P, S>(selector, options)
    }
}

/// Typed failure from whole-run capacity calculation.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum LnsDecisionEvidenceCapacityError {
    /// Selector proposal realization could not be bounded.
    #[error(transparent)]
    ProposalBound(#[from] crate::ProposalRealizationBoundError),
    /// A named capacity term overflowed canonical `u64`.
    #[error("decision-evidence capacity overflow while calculating {term}")]
    ArithmeticOverflow {
        /// Stable capacity term.
        term: &'static str,
    },
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "re-exported across the private decision-evidence module boundary"
)]
pub(crate) fn preflight<P, S>(
    selector: &S,
    options: &LnsOptions,
) -> Result<LnsDecisionEvidenceCapacity, LnsDecisionEvidenceCapacityError>
where
    P: ?Sized,
    S: DecisionEvidenceBoundedSelector<P>,
{
    preflight_mode::<P, S>(selector, options, false)
}

/// Computes the ordinary online bound with ordinary predecision records.
///
/// This remains a separate opt-in path so every existing front door retains
/// its exact admitted capacity.
#[expect(
    clippy::redundant_pub_crate,
    reason = "re-exported across the private decision-evidence module boundary"
)]
pub(crate) fn preflight_with_predecision<P, S>(
    selector: &S,
    options: &LnsOptions,
) -> Result<LnsDecisionEvidenceCapacity, LnsDecisionEvidenceCapacityError>
where
    P: ?Sized,
    S: DecisionEvidenceBoundedSelector<P>,
{
    preflight_mode::<P, S>(selector, options, true)
}

fn preflight_mode<P, S>(
    selector: &S,
    options: &LnsOptions,
    include_predecision: bool,
) -> Result<LnsDecisionEvidenceCapacity, LnsDecisionEvidenceCapacityError>
where
    P: ?Sized,
    S: DecisionEvidenceBoundedSelector<P>,
{
    let base_bound = selector.decision_evidence_proposal_bound(options)?;
    let base_proposals = base_bound.max_realized_proposals;
    let (refinement_multiplier, refinement_visits) = options
        .proposal_refiners
        .entries
        .iter()
        .filter(|entry| entry.enabled)
        .try_fold((1_u64, 0_u64), |(multiplier, visits), entry| {
            let layer_inputs =
                checked_mul(base_proposals, multiplier, "refinement operator visits")?;
            Ok::<_, LnsDecisionEvidenceCapacityError>((
                checked_mul(multiplier, entry.max_outputs_per_input, "refined proposals")?,
                checked_add(visits, layer_inputs, "refinement operator visits")?,
            ))
        })?;
    let proposals = checked_mul(base_proposals, refinement_multiplier, "realized proposals")?;
    let lineage_batches = if options
        .proposal_refiners
        .entries
        .iter()
        .any(|entry| entry.enabled)
    {
        base_bound.max_operator_visits
    } else {
        0
    };
    let pre_lns_visits = options
        .pre_lns_operators
        .entries
        .iter()
        .filter(|entry| entry.enabled)
        .try_fold(0_u64, |value, _entry| {
            checked_add(value, 1, "pre-lns operator visits")
        })?;
    let scheduled_visits = checked_add(
        pre_lns_visits,
        refinement_visits,
        "scheduled operator visits",
    )?;
    let operator_visits = checked_add(
        base_bound.max_operator_visits,
        scheduled_visits,
        "operator visit records",
    )?;
    let iterations = options.budget.effective_iteration_bound();
    // Every ordinary iteration can issue one selection request even when the
    // portfolio is empty. Exploration adds one synthetic step decision per
    // sweep request; with a non-empty portfolio, every additional root or
    // continuation request invokes at least one operator slot and is therefore
    // bounded by the selector's visit bound. This deliberately counts ordinary
    // requests twice rather than relying on transcript outcomes to recover a
    // tighter bound.
    let selection_requests = selection_request_bound(iterations, base_bound.max_operator_visits)?;
    let archive_actions = checked_mul(iterations, 4, "archive actions")?;
    let iteration_steps = checked_add(iterations, proposals, "step decisions")?;
    let step_records = checked_add(
        iteration_steps,
        selection_requests,
        "selection step decisions",
    )?;
    let proposal_records = checked_mul(proposals, 2, "proposal and rollback records")?;
    let exploration_restores = checked_mul(proposals, 2, "exploration restore outcomes")?;
    let archive_restores = checked_mul(iterations, 2, "archive restore outcomes")?;
    let restore_records = checked_add(
        exploration_restores,
        archive_restores,
        "searchable restores",
    )?;
    let installations = iterations;
    // Every configured visit appends exactly one selection transition. Only a
    // selected transition mints a searchable visit, so the visit count is also
    // the safe advancement bound independent of draft multiplicity.
    let applied = checked_add(proposals, pre_lns_visits, "applied transitions")?;
    let searchable_transitions = checked_add(applied, restore_records, "searchable transitions")?;
    let transitions = checked_add(
        searchable_transitions,
        installations,
        "trajectory installations",
    )?;
    // Pre-LNS commits initialize the ordinary seed; they are not live LNS best promotions.
    let promotions = proposals;
    let anchored_records = checked_add(2, step_records, "run anchors")?;
    let proposal_total = checked_add(anchored_records, proposal_records, "proposal records")?;
    let transition_total = checked_add(proposal_total, transitions, "applied transitions")?;
    let commit_total = checked_add(transition_total, installations, "trajectory commits")?;
    let promotion_total = checked_add(commit_total, promotions, "promotion records")?;
    let archive_total = checked_add(promotion_total, archive_actions, "archive records")?;
    let visit_total = checked_add(archive_total, operator_visits, "operator visit records")?;
    let base_records = checked_add(visit_total, lineage_batches, "refinement lineage records")?;
    let max_records = if include_predecision {
        checked_add(
            base_records,
            predecision_record_bound(iterations, base_bound.max_operator_visits)?,
            "predecision records",
        )?
    } else {
        base_records
    };
    let max_visits = checked_add(1, transitions, "search-state visits")?;
    Ok(LnsDecisionEvidenceCapacity {
        max_records,
        max_visits,
    })
}

fn predecision_record_bound(
    iterations: u64,
    operator_visits: u64,
) -> Result<u64, LnsDecisionEvidenceCapacityError> {
    let per_iteration = checked_mul(iterations, 3, "predecision per-iteration records")?;
    let visits = checked_add(
        per_iteration,
        operator_visits,
        "predecision operator attempts",
    )?;
    checked_add(2, visits, "predecision run-start records")
}

fn checked_add(
    left: u64,
    right: u64,
    term: &'static str,
) -> Result<u64, LnsDecisionEvidenceCapacityError> {
    left.checked_add(right)
        .ok_or(LnsDecisionEvidenceCapacityError::ArithmeticOverflow { term })
}

fn selection_request_bound(
    iterations: u64,
    operator_visits: u64,
) -> Result<u64, LnsDecisionEvidenceCapacityError> {
    checked_add(iterations, operator_visits, "selection requests")
}

fn checked_mul(
    left: u64,
    right: u64,
    term: &'static str,
) -> Result<u64, LnsDecisionEvidenceCapacityError> {
    left.checked_mul(right)
        .ok_or(LnsDecisionEvidenceCapacityError::ArithmeticOverflow { term })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedBoundSelector(u64);

    impl crate::NeighborhoodSelector<()> for FixedBoundSelector {
        fn select(
            &mut self,
            _problem: &(),
            _iteration: u64,
            _seed: u64,
        ) -> Option<crate::Neighborhood> {
            panic!("capacity preflight must not advance selector state")
        }
    }

    impl DecisionEvidenceBoundedSelector<()> for FixedBoundSelector {
        fn decision_evidence_proposal_bound(
            &self,
            _options: &LnsOptions,
        ) -> Result<ProposalRealizationBound, crate::ProposalRealizationBoundError> {
            Ok(ProposalRealizationBound {
                max_realized_proposals: self.0,
                max_operator_visits: self.0,
            })
        }
    }

    #[test]
    fn one_iteration_capacity_accounts_for_every_worst_case_record_family() {
        let capacity = preflight::<(), _>(&FixedBoundSelector(2), &LnsOptions::synthetic(1, 1))
            .expect("representable bound");

        assert_eq!(capacity.max_records, 30);
        assert_eq!(capacity.max_visits, 10);
    }

    #[test]
    fn opt_in_predecision_capacity_adds_only_the_declared_record_families() {
        let options = LnsOptions::synthetic(1, 1);
        let disabled =
            preflight::<(), _>(&FixedBoundSelector(2), &options).expect("disabled bound");
        let enabled = preflight_with_predecision::<(), _>(&FixedBoundSelector(2), &options)
            .expect("enabled bound");

        assert_eq!(disabled.max_records, 30);
        assert_eq!(enabled.max_records, 37);
        assert_eq!(enabled.max_visits, disabled.max_visits);
    }

    #[test]
    fn zero_work_still_admits_run_start_and_terminal_closure() {
        let capacity = preflight::<(), _>(&FixedBoundSelector(0), &LnsOptions::synthetic(1, 0))
            .expect("representable empty run");

        assert_eq!(capacity.max_records, 2);
        assert_eq!(capacity.max_visits, 1);
    }

    #[test]
    fn zero_work_predecision_capacity_adds_only_run_start_join_records() {
        let capacity = preflight_with_predecision::<(), _>(
            &FixedBoundSelector(0),
            &LnsOptions::synthetic(1, 0),
        )
        .expect("representable empty predecision run");

        assert_eq!(capacity.max_records, 4);
        assert_eq!(capacity.max_visits, 1);
    }

    #[test]
    fn predecision_capacity_overflow_is_typed() {
        assert_eq!(
            predecision_record_bound(u64::MAX, 0),
            Err(LnsDecisionEvidenceCapacityError::ArithmeticOverflow {
                term: "predecision per-iteration records",
            })
        );
    }

    #[test]
    fn multi_depth_selection_request_bound_admits_saturation() {
        let options = LnsOptions::synthetic(1, 1).with_exploration(
            crate::LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_max_sequence_depth(u8::MAX),
        );

        assert_eq!(
            selection_request_bound(options.budget.effective_iteration_bound(), u64::MAX - 1),
            Ok(u64::MAX)
        );
    }

    #[test]
    fn multi_depth_selection_request_bound_rejects_one_over_saturation() {
        let options = LnsOptions::synthetic(1, 1).with_exploration(
            crate::LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_max_sequence_depth(u8::MAX),
        );

        assert_eq!(
            selection_request_bound(options.budget.effective_iteration_bound(), u64::MAX),
            Err(LnsDecisionEvidenceCapacityError::ArithmeticOverflow {
                term: "selection requests",
            })
        );
    }
}
