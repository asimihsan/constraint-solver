// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact evidence-only operator-selection transcript contracts.

#![expect(
    clippy::expect_used,
    reason = "contract fixtures should fail loudly and keep assertions direct"
)]

use std::{cell::Cell, rc::Rc};

use constraint_solver_core::{
    DOMAIN_EVIDENCE_REF_SCHEMA_VERSION, DestroyOperatorKind, DomainEvidenceDigest,
    DomainEvidenceDigestAlgorithm, DomainEvidenceDigestEncoding, DomainEvidenceRef, EntityId,
    LnsOperatorAction, LnsOperatorSelector, Neighborhood, NeighborhoodSelectionAttempt,
    NeighborhoodSelectionAttemptOutcome, NeighborhoodSelector,
    OperatorSelectionAttemptOutcomeDraft, OperatorSelectionSlot, OperatorSelectionVisitKind,
    OperatorVisitIneligibleReason, OperatorVisitNoProposalReason,
};

#[derive(Clone, Copy)]
struct Toy;

#[derive(Clone, Copy)]
enum RichOutcome {
    Selected,
    Ineligible,
    NoProposal,
}

struct RichSelector {
    id: &'static str,
    outcome: RichOutcome,
    calls: Rc<Cell<u64>>,
    include_reference: bool,
}

impl NeighborhoodSelector<Toy> for RichSelector {
    fn selector_id(&self) -> &str {
        self.id
    }

    fn select(&mut self, _problem: &Toy, _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        Some(Neighborhood::new(
            "legacy-path",
            vec![EntityId::from("entity:focus")],
        ))
    }

    fn select_attempt(
        &mut self,
        _problem: &Toy,
        _iteration: u64,
        _seed: u64,
    ) -> NeighborhoodSelectionAttempt {
        self.calls.set(self.calls.get() + 1);
        let mut attempt = match self.outcome {
            RichOutcome::Selected => NeighborhoodSelectionAttempt::selected(Neighborhood::new(
                self.id,
                vec![EntityId::from("entity:focus")],
            )),
            RichOutcome::Ineligible => NeighborhoodSelectionAttempt::ineligible(
                OperatorVisitIneligibleReason::PreconditionsUnsatisfied,
            ),
            RichOutcome::NoProposal => NeighborhoodSelectionAttempt {
                outcome: NeighborhoodSelectionAttemptOutcome::EligibleNoProposal {
                    reason: OperatorVisitNoProposalReason::EmptyBatch,
                },
                domain_evidence: Vec::new(),
            },
        };
        if self.include_reference {
            attempt = attempt.with_domain_evidence(vec![domain_reference(self.id)]);
        }
        attempt
    }
}

struct LegacyCountingSelector {
    calls: Rc<Cell<u64>>,
}

impl NeighborhoodSelector<Toy> for LegacyCountingSelector {
    fn select(&mut self, _problem: &Toy, _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        self.calls.set(self.calls.get() + 1);
        Some(Neighborhood::new(
            "legacy",
            vec![EntityId::from("entity:focus")],
        ))
    }
}

#[test]
fn ordinary_transcript_preserves_mixed_invocation_order_and_domain_refs() {
    let first_calls = Rc::new(Cell::new(0));
    let second_calls = Rc::new(Cell::new(0));
    let mut selector = LnsOperatorSelector::round_robin("portfolio")
        .with_slot(slot(
            "op:ineligible",
            RichOutcome::Ineligible,
            Rc::clone(&first_calls),
            true,
        ))
        .expect("first slot")
        .with_slot(slot(
            "op:selected",
            RichOutcome::Selected,
            Rc::clone(&second_calls),
            false,
        ))
        .expect("second slot");

    let result = selector
        .select_with_transcript(&Toy, 4, 9)
        .expect("transcript occurrence");

    assert_eq!(result.neighborhood.expect("selected").name, "op:selected");
    assert_eq!(first_calls.get(), 1);
    assert_eq!(second_calls.get(), 1);
    assert_eq!(result.transcript.attempts.len(), 2);
    let first = &result.transcript.attempts[0];
    assert_eq!(first.action.operator_id.as_str(), "op:ineligible");
    assert_eq!(first.occurrence.kind, OperatorSelectionVisitKind::Selected);
    assert_eq!(first.occurrence.selection_ordinal, 0);
    assert_eq!(first.occurrence.record_index, 0);
    assert!(!first.selection_record.selected);
    assert!(!first.selection_record.eligibility.is_eligible());
    assert_eq!(
        first.domain_evidence,
        vec![domain_reference("op:ineligible")]
    );
    assert_eq!(
        first.outcome,
        OperatorSelectionAttemptOutcomeDraft::Ineligible {
            reason: OperatorVisitIneligibleReason::PreconditionsUnsatisfied,
        }
    );
    assert!(result.transcript.attempts[1].selection_record.selected);
}

#[test]
fn all_ineligible_transcript_retains_every_full_selection_record() {
    let mut selector = LnsOperatorSelector::round_robin("portfolio")
        .with_slot(slot(
            "op:ineligible",
            RichOutcome::Ineligible,
            Rc::new(Cell::new(0)),
            false,
        ))
        .expect("first slot")
        .with_slot(slot(
            "op:no-proposal",
            RichOutcome::NoProposal,
            Rc::new(Cell::new(0)),
            false,
        ))
        .expect("second slot");

    let result = selector
        .select_with_transcript(&Toy, 0, 7)
        .expect("transcript occurrence");

    assert!(result.neighborhood.is_none());
    assert_eq!(result.transcript.attempts.len(), 2);
    let records = result
        .transcript
        .attempts
        .iter()
        .map(|attempt| &attempt.selection_record)
        .collect::<Vec<_>>();
    assert_eq!(records[0].operator_id.as_str(), "op:ineligible");
    assert_eq!(records[1].operator_id.as_str(), "op:no-proposal");
    assert!(records.iter().all(|record| !record.selected));
    assert!(
        records
            .iter()
            .all(|record| !record.eligibility.is_eligible())
    );
    assert_eq!(
        result.transcript.attempts[1].outcome,
        OperatorSelectionAttemptOutcomeDraft::EligibleNoProposal {
            reason: OperatorVisitNoProposalReason::EmptyBatch,
        }
    );
}

#[test]
fn sweep_transcript_captures_each_round_without_extra_child_calls() {
    let first_calls = Rc::new(Cell::new(0));
    let second_calls = Rc::new(Cell::new(0));
    let mut selector = LnsOperatorSelector::round_robin("portfolio")
        .with_slot(slot(
            "op:a",
            RichOutcome::Selected,
            Rc::clone(&first_calls),
            false,
        ))
        .expect("first slot")
        .with_slot(slot(
            "op:b",
            RichOutcome::Ineligible,
            Rc::clone(&second_calls),
            false,
        ))
        .expect("second slot");

    let result = selector
        .exploration_sweep_with_transcript(&Toy, 0, 11, 2)
        .expect("transcript occurrence");

    assert_eq!(result.neighborhoods.len(), 2);
    assert_eq!(first_calls.get(), 2);
    assert_eq!(second_calls.get(), 2);
    assert_eq!(result.transcript.attempts.len(), 4);
    let occurrences = result
        .transcript
        .attempts
        .iter()
        .map(|attempt| {
            (
                attempt.occurrence.kind,
                attempt.occurrence.selection_ordinal,
                attempt.occurrence.sweep_round,
                attempt.occurrence.record_index,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        occurrences,
        vec![
            (OperatorSelectionVisitKind::Sweep, 0, Some(0), 0),
            (OperatorSelectionVisitKind::Sweep, 0, Some(0), 1),
            (OperatorSelectionVisitKind::Sweep, 0, Some(1), 0),
            (OperatorSelectionVisitKind::Sweep, 0, Some(1), 1),
        ]
    );
}

#[test]
fn default_attempt_mapping_matches_legacy_result_and_call_count() {
    let legacy_calls = Rc::new(Cell::new(0));
    let transcript_calls = Rc::new(Cell::new(0));
    let mut legacy = LnsOperatorSelector::round_robin("portfolio")
        .with_slot(legacy_slot(Rc::clone(&legacy_calls)))
        .expect("legacy slot");
    let mut transcript = LnsOperatorSelector::round_robin("portfolio")
        .with_slot(legacy_slot(Rc::clone(&transcript_calls)))
        .expect("transcript slot");

    let legacy_result = legacy.select(&Toy, 3, 5);
    let transcript_result = transcript
        .select_with_transcript(&Toy, 3, 5)
        .expect("transcript occurrence");

    assert_eq!(transcript_result.neighborhood, legacy_result);
    assert_eq!(legacy_calls.get(), 1);
    assert_eq!(transcript_calls.get(), 1);
    assert_eq!(transcript_result.transcript.attempts.len(), 1);
    assert_eq!(
        transcript_result.transcript.attempts[0]
            .domain_evidence
            .as_slice(),
        []
    );
}

#[test]
fn rich_attempt_override_is_evidence_only_and_does_not_change_legacy_selection() {
    let attempt_calls = Rc::new(Cell::new(0));
    let mut selector = LnsOperatorSelector::round_robin("portfolio")
        .with_slot(slot(
            "op:rich",
            RichOutcome::Ineligible,
            Rc::clone(&attempt_calls),
            false,
        ))
        .expect("rich slot");

    let selected = selector.select(&Toy, 0, 7).expect("legacy child result");

    assert_eq!(selected.name, "legacy-path");
    assert_eq!(attempt_calls.get(), 0);
}

#[test]
fn unconfigured_portfolio_emits_no_operator_attempt() {
    let mut selector = LnsOperatorSelector::<Toy>::round_robin("empty-portfolio");

    let result = selector
        .select_with_transcript(&Toy, 0, 7)
        .expect("transcript occurrence");

    assert!(result.neighborhood.is_none());
    assert_eq!(result.transcript.attempts.as_slice(), []);
}

#[test]
fn transcript_validation_rejects_fabricated_shape_and_selected_flag() {
    let mut selector = LnsOperatorSelector::round_robin("portfolio")
        .with_slot(slot(
            "op:selected",
            RichOutcome::Selected,
            Rc::new(Cell::new(0)),
            false,
        ))
        .expect("slot");
    let result = selector
        .select_with_transcript(&Toy, 0, 7)
        .expect("transcript");
    result.validate().expect("honest transcript");

    let mut wrong_kind = result.clone();
    wrong_kind.transcript.attempts[0].occurrence.kind = OperatorSelectionVisitKind::Sweep;
    assert!(wrong_kind.validate().is_err());
    let mut wrong_flag = result;
    wrong_flag.transcript.attempts[0].selection_record.selected = false;
    assert!(wrong_flag.validate().is_err());
}

#[test]
fn sweep_validation_rejects_reordered_payloads_and_occurrences() {
    let mut selector = LnsOperatorSelector::round_robin("portfolio")
        .with_slot(slot(
            "op:a",
            RichOutcome::Selected,
            Rc::new(Cell::new(0)),
            false,
        ))
        .expect("first")
        .with_slot(slot(
            "op:b",
            RichOutcome::Selected,
            Rc::new(Cell::new(0)),
            false,
        ))
        .expect("second");
    let result = selector
        .exploration_sweep_with_transcript(&Toy, 0, 7, 1)
        .expect("transcript");
    result.validate(1).expect("honest transcript");

    let mut reordered = result.clone();
    reordered.neighborhoods.reverse();
    assert!(reordered.validate(1).is_err());
    let mut duplicate = result;
    duplicate.transcript.attempts[1].occurrence.record_index = 0;
    assert!(duplicate.validate(1).is_err());

    let mut multi_round_selector = LnsOperatorSelector::round_robin("portfolio")
        .with_slot(slot(
            "op:a",
            RichOutcome::Selected,
            Rc::new(Cell::new(0)),
            false,
        ))
        .expect("first")
        .with_slot(slot(
            "op:b",
            RichOutcome::Selected,
            Rc::new(Cell::new(0)),
            false,
        ))
        .expect("second");
    let complete = multi_round_selector
        .exploration_sweep_with_transcript(&Toy, 0, 7, 2)
        .expect("two rounds");
    let mut skipped_first = complete.clone();
    for attempt in &mut skipped_first.transcript.attempts {
        attempt.occurrence.sweep_round = attempt.occurrence.sweep_round.map(|round| round + 1);
    }
    assert!(skipped_first.validate(2).is_err());
    let mut missing_trailing = complete.clone();
    missing_trailing
        .transcript
        .attempts
        .retain(|attempt| attempt.occurrence.sweep_round == Some(0));
    missing_trailing.neighborhoods.truncate(2);
    assert!(missing_trailing.validate(2).is_err());
    let mut changed_slots = complete;
    changed_slots.transcript.attempts[3].action.repair_config_id =
        constraint_solver_core::RepairConfigId::from("repair-config:changed");
    assert!(changed_slots.validate(2).is_err());
}

fn slot(
    action_id: &'static str,
    outcome: RichOutcome,
    calls: Rc<Cell<u64>>,
    include_reference: bool,
) -> OperatorSelectionSlot<Toy> {
    OperatorSelectionSlot::new(
        action(action_id),
        RichSelector {
            id: action_id,
            outcome,
            calls,
            include_reference,
        },
    )
    .expect("valid rich slot")
}

fn legacy_slot(calls: Rc<Cell<u64>>) -> OperatorSelectionSlot<Toy> {
    OperatorSelectionSlot::new(action("op:legacy"), LegacyCountingSelector { calls })
        .expect("valid legacy slot")
}

fn action(action_id: &str) -> LnsOperatorAction {
    LnsOperatorAction::new(action_id, DestroyOperatorKind::selector(action_id))
}

fn domain_reference(subject_id: &str) -> DomainEvidenceRef {
    DomainEvidenceRef {
        schema_version: DOMAIN_EVIDENCE_REF_SCHEMA_VERSION,
        evidence_kind: "test-attempt".to_owned(),
        evidence_schema_version: 1,
        subject_id: subject_id.to_owned(),
        payload_digest: DomainEvidenceDigest {
            algorithm: DomainEvidenceDigestAlgorithm::Sha256,
            encoding: DomainEvidenceDigestEncoding::LowerHex,
            value: "a".repeat(64),
        },
        payload_bytes: 1,
        subject_count: 1,
    }
}
