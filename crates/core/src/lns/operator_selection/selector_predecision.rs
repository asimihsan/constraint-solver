// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Pure pre-choice projections and the ordinary predecision invocation hook.

#![expect(
    clippy::multiple_inherent_impl,
    reason = "predecision-only selector APIs are isolated from the main implementation"
)]

use super::LnsOperatorSelector;
use crate::{
    LnsOperatorAction, LnsRunError, OperatorSelectionAttemptResult,
    OperatorSelectionVisitOccurrence, ProposalBoundProjection, ProposalRealizationBound,
    ProposalRealizationBoundError,
};

impl<P> LnsOperatorSelector<P> {
    /// Projects immutable proposal-bound authority from this finalized selector.
    ///
    /// The returned value exposes no mutable selector internals and cannot be
    /// constructed from serialized evidence.
    pub fn proposal_bound_projection(
        &self,
    ) -> Result<ProposalBoundProjection, ProposalRealizationBoundError> {
        ProposalBoundProjection::from_slots(&self.slots)
    }

    /// Returns the inclusive per-run upper bound on realized repair proposals.
    pub fn proposal_realization_bound(
        &self,
        options: &crate::LnsOptions,
    ) -> Result<ProposalRealizationBound, ProposalRealizationBoundError> {
        let projection = self.proposal_bound_projection()?;
        projection.proposal_realization_bound(options)
    }

    /// Returns configured actions in immutable registration order before RNG.
    pub(crate) fn configured_predecision_actions(&self) -> Vec<LnsOperatorAction> {
        self.slots
            .iter()
            .map(|slot| slot.action().clone())
            .collect()
    }

    /// Selects with one fallible callback after each choice and before its child.
    #[expect(
        clippy::type_complexity,
        reason = "the exact pre-choice callback keeps action and occurrence explicit"
    )]
    pub(crate) fn select_with_predecision_hook(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
        eligibility: Vec<crate::OperatorEligibility>,
        hook: &mut dyn FnMut(
            &P,
            &LnsOperatorAction,
            &OperatorSelectionVisitOccurrence,
        ) -> Result<(), LnsRunError>,
    ) -> Result<OperatorSelectionAttemptResult, LnsRunError> {
        let ordinal = self.allocate_transcript_ordinal()?;
        let result = self.execute_selection_with_hook(
            problem,
            iteration,
            seed,
            Some(ordinal),
            eligibility,
            hook,
        )?;
        if let Some(error) = result.policy_error {
            return Err(crate::OperatorSelectionTranscriptError::PolicyFailed { error }.into());
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use super::*;
    use crate::{
        DestroyOperatorKind, Neighborhood, NeighborhoodSelector, OperatorSelectionPolicy,
        OperatorSelectionSlot,
    };

    struct LoggedSelector {
        id: &'static str,
        result: Option<Neighborhood>,
        log: Rc<RefCell<Vec<String>>>,
    }

    impl NeighborhoodSelector<()> for LoggedSelector {
        fn selector_id(&self) -> &str {
            self.id
        }

        fn select(&mut self, _problem: &(), _iteration: u64, _seed: u64) -> Option<Neighborhood> {
            self.log.borrow_mut().push(format!("child:{}", self.id));
            self.result.clone()
        }
    }

    fn action(id: &str) -> LnsOperatorAction {
        LnsOperatorAction::new(id, DestroyOperatorKind::domain(format!("family:{id}")))
    }

    #[test]
    fn projection_and_hook_preserve_registration_and_attempt_order() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut selector =
            LnsOperatorSelector::new("portfolio", OperatorSelectionPolicy::RoundRobin)
                .with_slot(
                    OperatorSelectionSlot::new(
                        action("operator:a"),
                        LoggedSelector {
                            id: "a",
                            result: None,
                            log: Rc::clone(&log),
                        },
                    )
                    .expect("slot a"),
                )
                .expect("register a")
                .with_slot(
                    OperatorSelectionSlot::new(
                        action("operator:b"),
                        LoggedSelector {
                            id: "b",
                            result: Some(Neighborhood::new("b", Vec::new())),
                            log: Rc::clone(&log),
                        },
                    )
                    .expect("slot b"),
                )
                .expect("register b");

        assert_eq!(
            selector
                .configured_predecision_actions()
                .iter()
                .map(|entry| entry.operator_id.as_str())
                .collect::<Vec<_>>(),
            ["operator:a", "operator:b"]
        );

        let mut hook = |(): &(),
                        selected: &LnsOperatorAction,
                        occurrence: &OperatorSelectionVisitOccurrence| {
            log.borrow_mut().push(format!(
                "hook:{}:{}:{}",
                selected.operator_id.as_str(),
                occurrence.selection_ordinal,
                occurrence.record_index
            ));
            Ok(())
        };
        let result = selector
            .select_with_predecision_hook(
                &(),
                0,
                7,
                vec![
                    crate::OperatorEligibility::Eligible,
                    crate::OperatorEligibility::Eligible,
                ],
                &mut hook,
            )
            .expect("hooked selection");

        assert!(result.neighborhood.is_some());
        assert_eq!(
            *log.borrow(),
            [
                "hook:operator:a:0:0",
                "child:a",
                "hook:operator:b:0:1",
                "child:b"
            ]
        );
    }

    #[test]
    fn hook_error_returns_before_the_selected_child_is_invoked() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut selector =
            LnsOperatorSelector::new("portfolio", OperatorSelectionPolicy::RoundRobin)
                .with_slot(
                    OperatorSelectionSlot::new(
                        action("operator:a"),
                        LoggedSelector {
                            id: "a",
                            result: Some(Neighborhood::new("a", Vec::new())),
                            log: Rc::clone(&log),
                        },
                    )
                    .expect("slot"),
                )
                .expect("register");
        let mut hook = |(): &(), _: &LnsOperatorAction, _: &OperatorSelectionVisitOccurrence| {
            log.borrow_mut().push("hook:error".to_owned());
            Err(crate::OperatorSelectionTranscriptError::InvalidDecisionEvidence.into())
        };

        let error = selector
            .select_with_predecision_hook(
                &(),
                0,
                7,
                vec![crate::OperatorEligibility::Eligible],
                &mut hook,
            )
            .expect_err("hook rejection must fail before child invocation");

        assert!(matches!(
            error,
            LnsRunError::OperatorSelectionTranscript(
                crate::OperatorSelectionTranscriptError::InvalidDecisionEvidence
            )
        ));
        assert_eq!(*log.borrow(), ["hook:error"]);
    }

    #[test]
    fn prechoice_ineligible_slot_is_neither_chosen_nor_invoked() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut selector =
            LnsOperatorSelector::new("portfolio", OperatorSelectionPolicy::RoundRobin)
                .with_slot(
                    OperatorSelectionSlot::new(
                        action("operator:a"),
                        LoggedSelector {
                            id: "a",
                            result: Some(Neighborhood::new("a", Vec::new())),
                            log: Rc::clone(&log),
                        },
                    )
                    .expect("slot a"),
                )
                .expect("register a")
                .with_slot(
                    OperatorSelectionSlot::new(
                        action("operator:b"),
                        LoggedSelector {
                            id: "b",
                            result: Some(Neighborhood::new("b", Vec::new())),
                            log: Rc::clone(&log),
                        },
                    )
                    .expect("slot b"),
                )
                .expect("register b");
        let mut hook =
            |(): &(), selected: &LnsOperatorAction, _: &OperatorSelectionVisitOccurrence| {
                log.borrow_mut()
                    .push(format!("hook:{}", selected.operator_id.as_str()));
                Ok(())
            };

        let result = selector
            .select_with_predecision_hook(
                &(),
                0,
                7,
                vec![
                    crate::OperatorEligibility::Ineligible {
                        reason: crate::OperatorIneligibilityReason::Disabled,
                    },
                    crate::OperatorEligibility::Eligible,
                ],
                &mut hook,
            )
            .expect("eligible second slot");

        assert!(result.neighborhood.is_some());
        assert_eq!(*log.borrow(), ["hook:operator:b", "child:b"]);
        assert_eq!(result.transcript.attempts.len(), 1);
        assert_eq!(
            result.transcript.attempts[0].action.operator_id.as_str(),
            "operator:b"
        );
    }
}
