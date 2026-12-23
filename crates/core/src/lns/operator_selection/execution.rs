// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shared legacy and evidence-only operator-selector execution paths.

#![expect(
    clippy::multiple_inherent_impl,
    reason = "selector execution is split from policy and reward bookkeeping"
)]

use crate::{
    Neighborhood, OperatorSelectionVisitKind, OperatorSelectionVisitOccurrence,
    ReproducibleRng as _, SelectorId,
};

use super::super::policy_capability::OperatorSelectionPolicyCapability as _;
use super::super::{
    NeighborhoodSelectionAttempt, NeighborhoodSelectionAttemptOutcome, OperatorEligibility,
    OperatorIneligibilityReason, OperatorSelectionAttemptOutcomeDraft,
    OperatorSelectionAttemptRecord, OperatorSelectionAttemptResult, OperatorSelectionPolicyKind,
    OperatorSelectionSweepResult, OperatorSelectionTranscript,
};
use super::{LnsOperatorSelector, evidence_record_index};

#[derive(Clone, Copy)]
struct SweepRoundRequest {
    iteration: u64,
    seed: u64,
    round: u64,
    transcript_ordinal: Option<u64>,
}

impl<P> LnsOperatorSelector<P> {
    pub(super) fn execute_selection(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
        transcript_ordinal: Option<u64>,
    ) -> OperatorSelectionAttemptResult {
        let mut no_hook = |_: &P,
                           _: &crate::LnsOperatorAction,
                           _: &OperatorSelectionVisitOccurrence|
         -> Result<(), std::convert::Infallible> { Ok(()) };
        match self.execute_selection_with_hook(
            problem,
            iteration,
            seed,
            transcript_ordinal,
            vec![OperatorEligibility::Eligible; self.slots.len()],
            &mut no_hook,
        ) {
            Ok(result) => result,
            Err(never) => match never {},
        }
    }

    #[expect(
        clippy::type_complexity,
        reason = "the exact pre-choice callback keeps action and occurrence explicit"
    )]
    #[expect(
        clippy::too_many_arguments,
        reason = "selection context, eligibility authority, and pre-child hook stay explicit"
    )]
    pub(super) fn execute_selection_with_hook<E>(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
        transcript_ordinal: Option<u64>,
        mut eligibility: Vec<OperatorEligibility>,
        hook: &mut dyn FnMut(
            &P,
            &crate::LnsOperatorAction,
            &OperatorSelectionVisitOccurrence,
        ) -> Result<(), E>,
    ) -> Result<OperatorSelectionAttemptResult, E> {
        let mut transcript = OperatorSelectionTranscript {
            selection_ordinal: transcript_ordinal.unwrap_or_default(),
            attempts: Vec::new(),
        };
        if self.slots.is_empty() {
            return Ok(OperatorSelectionAttemptResult {
                neighborhood: None,
                transcript,
                policy_error: None,
            });
        }
        let policy = self.policy_kind();
        // Every policy receives the seeded selection stream, drawing or not;
        // only policies that actually draw carry RNG evidence.
        let mut rng = self.selection_rng(iteration, seed);
        let rng_evidence = policy.uses_selection_rng().then(|| rng.evidence());
        debug_assert_eq!(
            eligibility.len(),
            self.slots.len(),
            "pre-choice eligibility must align with registered slots"
        );
        while eligibility.iter().any(OperatorEligibility::is_eligible) {
            let slot_choice = match self.choose_slot(policy, &eligibility, &mut rng) {
                Ok(choice) => choice,
                Err(error) => {
                    return Ok(OperatorSelectionAttemptResult {
                        neighborhood: None,
                        transcript,
                        policy_error: Some(error),
                    });
                }
            };
            let Some(slot_index) = slot_choice else {
                break;
            };
            let occurrence = OperatorSelectionVisitOccurrence {
                kind: OperatorSelectionVisitKind::Selected,
                selection_ordinal: transcript.selection_ordinal,
                sweep_round: None,
                record_index: evidence_record_index(slot_index),
            };
            hook(problem, self.slots[slot_index].action(), &occurrence)?;
            let attempt = self.invoke_slot(
                slot_index,
                problem,
                iteration,
                seed,
                transcript_ordinal.is_some(),
            );
            let selected_success = matches!(
                attempt.outcome,
                NeighborhoodSelectionAttemptOutcome::Selected(_)
            );
            if !selected_success {
                eligibility[slot_index] = legacy_ineligible();
            }
            if transcript_ordinal.is_some() {
                transcript.attempts.push(OperatorSelectionAttemptRecord {
                    action: self.slots[slot_index].action().clone(),
                    occurrence,
                    selection_record: self.attempt_selection_record(
                        policy,
                        &eligibility,
                        slot_index,
                        selected_success,
                    ),
                    outcome: OperatorSelectionAttemptOutcomeDraft::from(&attempt.outcome),
                    selected_receipt: None,
                    domain_evidence: attempt.domain_evidence.clone(),
                });
            }
            let NeighborhoodSelectionAttemptOutcome::Selected(boxed_neighborhood) = attempt.outcome
            else {
                continue;
            };
            let mut neighborhood = *boxed_neighborhood;
            attach_selector_id(&mut neighborhood, self.slots[slot_index].selector_id());
            let evidence = self.evidence(policy, &eligibility, slot_index, iteration, rng_evidence);
            let enriched_neighborhood = neighborhood.with_operator_selection(evidence);
            if let Some(record) = transcript.attempts.last_mut() {
                record.selected_receipt = Some(crate::SelectedNeighborhoodReceipt::new(
                    record.occurrence.clone(),
                    &enriched_neighborhood,
                ));
            }
            return Ok(OperatorSelectionAttemptResult {
                neighborhood: Some(enriched_neighborhood),
                transcript,
                policy_error: None,
            });
        }
        Ok(OperatorSelectionAttemptResult {
            neighborhood: None,
            transcript,
            policy_error: None,
        })
    }

    pub(super) fn execute_sweep(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
        rounds: u64,
        transcript_ordinal: Option<u64>,
    ) -> OperatorSelectionSweepResult {
        let mut result = OperatorSelectionSweepResult {
            neighborhoods: Vec::new(),
            transcript: OperatorSelectionTranscript {
                selection_ordinal: transcript_ordinal.unwrap_or_default(),
                attempts: Vec::new(),
            },
        };
        for round in 0..rounds {
            self.execute_sweep_round(
                problem,
                SweepRoundRequest {
                    iteration,
                    seed: seed.wrapping_add(round),
                    round,
                    transcript_ordinal,
                },
                &mut result,
            );
        }
        result
    }

    fn execute_sweep_round(
        &mut self,
        problem: &P,
        request: SweepRoundRequest,
        result: &mut OperatorSelectionSweepResult,
    ) {
        let mut eligibility = vec![OperatorEligibility::Eligible; self.slots.len()];
        let mut selected = Vec::new();
        for slot_index in 0..self.slots.len() {
            let attempt = self.invoke_slot(
                slot_index,
                problem,
                request.iteration,
                request.seed,
                request.transcript_ordinal.is_some(),
            );
            let selected_success = matches!(
                attempt.outcome,
                NeighborhoodSelectionAttemptOutcome::Selected(_)
            );
            if !selected_success {
                eligibility[slot_index] = legacy_ineligible();
            }
            if let Some(selection_ordinal) = request.transcript_ordinal {
                result
                    .transcript
                    .attempts
                    .push(OperatorSelectionAttemptRecord {
                        action: self.slots[slot_index].action().clone(),
                        occurrence: OperatorSelectionVisitOccurrence {
                            kind: OperatorSelectionVisitKind::Sweep,
                            selection_ordinal,
                            sweep_round: Some(request.round),
                            record_index: evidence_record_index(slot_index),
                        },
                        selection_record: self.attempt_selection_record(
                            OperatorSelectionPolicyKind::PortfolioSweep,
                            &eligibility,
                            slot_index,
                            selected_success,
                        ),
                        outcome: OperatorSelectionAttemptOutcomeDraft::from(&attempt.outcome),
                        selected_receipt: None,
                        domain_evidence: attempt.domain_evidence.clone(),
                    });
            }
            let NeighborhoodSelectionAttemptOutcome::Selected(boxed_neighborhood) = attempt.outcome
            else {
                continue;
            };
            let mut neighborhood = *boxed_neighborhood;
            attach_selector_id(&mut neighborhood, self.slots[slot_index].selector_id());
            selected.push((slot_index, neighborhood));
        }
        for (slot_index, neighborhood) in selected {
            let enriched_neighborhood = neighborhood.with_operator_selection(self.evidence(
                OperatorSelectionPolicyKind::PortfolioSweep,
                &eligibility,
                slot_index,
                request.iteration,
                None,
            ));
            let record_index = evidence_record_index(slot_index);
            if let Some(record) = result.transcript.attempts.iter_mut().rev().find(|attempt| {
                attempt.occurrence.sweep_round == Some(request.round)
                    && attempt.occurrence.record_index == record_index
            }) {
                record.selected_receipt = Some(crate::SelectedNeighborhoodReceipt::new(
                    record.occurrence.clone(),
                    &enriched_neighborhood,
                ));
            }
            result.neighborhoods.push(enriched_neighborhood);
        }
    }

    fn invoke_slot(
        &mut self,
        slot_index: usize,
        problem: &P,
        iteration: u64,
        seed: u64,
        evidence_enabled: bool,
    ) -> NeighborhoodSelectionAttempt {
        if evidence_enabled {
            return self.slots[slot_index].select_attempt(problem, iteration, seed);
        }
        self.slots[slot_index]
            .select(problem, iteration, seed)
            .map_or_else(
                || {
                    NeighborhoodSelectionAttempt::ineligible(
                        crate::OperatorVisitIneligibleReason::SelectorReturnedNoNeighborhood,
                    )
                },
                NeighborhoodSelectionAttempt::selected,
            )
    }
}

const fn legacy_ineligible() -> OperatorEligibility {
    OperatorEligibility::Ineligible {
        reason: OperatorIneligibilityReason::SelectorReturnedNoNeighborhood,
    }
}

fn attach_selector_id(neighborhood: &mut Neighborhood, selector_id: &str) {
    if neighborhood.selector_id.is_none() {
        neighborhood.selector_id = Some(SelectorId::from(selector_id));
    }
}
