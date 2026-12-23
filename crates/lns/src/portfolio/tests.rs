// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{ProposalContext, ProposalData, ProposalMenu, Propose};
use proptest::prelude::*;
use std::marker::PhantomData;

#[path = "tests/binding.rs"]
mod binding;
#[path = "tests/lifecycle.rs"]
mod lifecycle;

#[derive(Clone, Debug, Eq, PartialEq)]
struct TestProblem;

impl Problem for TestProblem {
    type State = ();
    type Quality = crate::NoQuality;
    type Evaluation = crate::FeasibilityFirstScore<crate::NoQuality>;
    type Inventory = ();
    type StateKey = ();
    type Menu = Vec<()>;
    type ActionEvidence = ();
    type CandidateEvidence = ();
    type RequestAtom = ();
    type RealizedAtom = ();
    type DecisionAtom = ();
    type DecisionValue = ();
    type RealizationValidationError = ();
    type FinalValidationError = crate::PhaseFailure;
    type Work = crate::CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &()
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, _state: &crate::EvaluatedState<Self>) -> Self::Menu {
        Vec::new()
    }

    fn requested_scope(
        &self,
        _action: &Self::ActionEvidence,
    ) -> crate::OrderedValues<Self::RequestAtom> {
        crate::OrderedValues::try_new(Vec::new()).expect("an empty ordered domain is valid")
    }

    fn evaluate_with_work(
        &self,
        _state: &Self::State,
        _context: crate::EvaluationContext,
    ) -> (Self::Evaluation, crate::EvaluationUsed<Self>) {
        (
            crate::FeasibilityFirstScore::new(
                constraint_solver_model::ViolationCount::new(0),
                crate::NoQuality,
            ),
            crate::CountedWork(0),
        )
    }

    fn validate_candidate_submission(
        &self,
        _current: &crate::EvaluatedState<Self>,
        _facts: &crate::CandidateFacts<Self>,
        _state: &Self::State,
    ) -> Result<(), crate::CandidateValidationError<Self>> {
        Ok(())
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &crate::EvaluatedState<Self>,
        _candidate: &crate::EvaluatedCandidateFacts<'_, Self>,
    ) -> crate::PhaseExecution<(), crate::CountedWork, crate::PhaseFailure> {
        crate::PhaseExecution::failed(
            crate::CountedWork(0),
            crate::PhaseFailure::new(crate::PhaseFailureCode::OutputRejected, 0),
        )
    }
}

struct TestOperator;

struct FirstSelector;

impl PortfolioSelectionPolicy<TestProblem> for FirstSelector {
    type PolicyView = ();
    type ArbitrationUsed = crate::CountedSelectionArbitration;

    fn select<'portfolio, 'transaction>(
        &self,
        mut menu: OperatorMenu<'portfolio, 'transaction, TestProblem>,
        _policy: &(),
        _rng: &mut crate::DeterministicRng,
    ) -> crate::OperatorSelectionResult<'portfolio, 'transaction, TestProblem, Self::ArbitrationUsed>
    {
        let capability = menu.next_capability().expect("first capability");
        menu.select(capability, crate::CountedSelectionArbitration(1))
    }
}

impl Propose<TestProblem> for TestOperator {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        _context: ProposalContext<'_, TestProblem, Self::PolicyView>,
        _menu: ProposalMenu<'menu, TestProblem>,
    ) -> ProposalData<'menu, TestProblem> {
        panic!("the compile-only operator must not be dispatched in this slice")
    }
}

struct RootPolicy {
    first: FirstPolicy,
    second: SecondPolicy,
}

struct RootPolicyState(RootPolicy);

impl crate::ReadOnlyPolicy for RootPolicyState {
    type View = RootPolicy;

    fn view(&self) -> &Self::View {
        &self.0
    }
}

struct FirstPolicy;
struct SecondPolicy;

struct ViewOperator<View>(PhantomData<fn() -> View>);

impl<View> ViewOperator<View> {
    const fn new() -> Self {
        Self(PhantomData)
    }
}

impl<View: 'static> Propose<TestProblem> for ViewOperator<View> {
    type PolicyView = View;

    fn propose<'menu>(
        &mut self,
        _context: ProposalContext<'_, TestProblem, Self::PolicyView>,
        _menu: ProposalMenu<'menu, TestProblem>,
    ) -> ProposalData<'menu, TestProblem> {
        panic!("the compile-only operator must not be dispatched in this slice")
    }
}

struct FirstPolicyAdapter;

impl PolicyViewAdapter<RootPolicy> for FirstPolicyAdapter {
    type MemberView = FirstPolicy;

    fn adapt<'view>(&self, root: &'view RootPolicy) -> &'view Self::MemberView {
        &root.first
    }
}

struct SecondPolicyAdapter;

impl PolicyViewAdapter<RootPolicy> for SecondPolicyAdapter {
    type MemberView = SecondPolicy;

    fn adapt<'view>(&self, root: &'view RootPolicy) -> &'view Self::MemberView {
        &root.second
    }
}

#[test]
fn declaration_rejects_empty_and_duplicate_names() {
    assert_eq!(
        DeclaredPortfolio::<TestProblem>::new([]),
        Err(PortfolioDeclarationError::Empty)
    );

    let duplicate = DeclaredPortfolio::<TestProblem>::new([
        OperatorDescriptor::new("repair"),
        OperatorDescriptor::new("repair"),
    ]);
    assert_eq!(
        duplicate,
        Err(PortfolioDeclarationError::DuplicateName {
            name: OperatorName::new("repair"),
            first: 0,
            second: 1,
        })
    );
    assert_eq!(
        duplicate.expect_err("duplicate name").to_string(),
        "operator portfolio contains duplicate operator name repair at declaration indices 0 and 1"
    );
}

#[test]
fn declaration_preserves_order_and_mints_dense_library_ordinals() {
    let portfolio = DeclaredPortfolio::<TestProblem>::new([
        OperatorDescriptor::new("first"),
        OperatorDescriptor::new("second"),
        OperatorDescriptor::new("third"),
    ])
    .expect("valid declaration");

    let names: Vec<_> = portfolio
        .operators()
        .iter()
        .map(|operator| operator.name().as_str())
        .collect();
    assert_eq!(names, ["first", "second", "third"]);
    let ordinals: Vec<_> = portfolio
        .iter()
        .map(DeclaredOperator::ordinal)
        .map(OperatorOrdinal::get)
        .collect();
    assert_eq!(ordinals, [0, 1, 2]);
    assert_eq!(portfolio.iter().count(), portfolio.len());
}

#[test]
fn declaration_rejects_empty_name() {
    assert_eq!(
        DeclaredPortfolio::<TestProblem>::new([OperatorDescriptor::new("")]),
        Err(PortfolioDeclarationError::EmptyName { index: 0 })
    );
}

#[test]
fn portfolio_builder_derives_one_declaration_from_owned_entries() {
    let portfolio =
        OperatorPortfolio::<TestProblem, crate::NoPolicy, crate::NoPolicy, FirstSelector>::builder(
        )
        .entries(vec![
            OperatorEntry::new("first", TestOperator),
            OperatorEntry::new("second", TestOperator),
        ])
        .selector(FirstSelector)
        .try_build()
        .expect("distinct nonempty entry names form a valid portfolio");

    assert_eq!(
        portfolio.len(),
        2,
        "both owned operators remain in the portfolio"
    );
    assert_eq!(
        portfolio
            .operators()
            .iter()
            .map(|entry| entry.name().as_str())
            .collect::<Vec<_>>(),
        ["first", "second"],
        "the declaration is derived from the same entries used for dispatch"
    );
    let source = ProposalSource::portfolio(portfolio);
    assert_eq!(source.kind(), ProposalSourceKind::Portfolio);
}

#[test]
fn portfolio_adapts_distinct_member_policy_views_without_downcasting() {
    let portfolio =
        OperatorPortfolio::<TestProblem, RootPolicyState, crate::NoPolicy, FirstSelector>::builder(
        )
        .entries(vec![
            OperatorEntry::new_with_adapter(
                "first",
                ViewOperator::<FirstPolicy>::new(),
                FirstPolicyAdapter,
            ),
            OperatorEntry::new_with_adapter(
                "second",
                ViewOperator::<SecondPolicy>::new(),
                SecondPolicyAdapter,
            ),
        ])
        .selector(FirstSelector)
        .try_build()
        .expect("typed member adapters form one heterogeneous portfolio");

    assert_eq!(portfolio.operators().len(), 2);
}

#[test]
fn direct_source_is_a_sealed_single_authority() {
    let source = ProposalSource::direct(DirectProposalSource::new(TestOperator));
    assert_eq!(source.kind(), ProposalSourceKind::Direct);
}

#[test]
fn operator_menu_selects_a_consuming_capability_without_an_index() {
    let declaration = DeclaredPortfolio::<TestProblem>::new([
        OperatorDescriptor::new("first"),
        OperatorDescriptor::new("second"),
    ])
    .expect("fixture declaration is valid");
    let menu_scope = super::menu::MenuScopeToken::new();
    let transaction_scope = super::menu::TransactionScopeToken::new();
    let mut menu = OperatorMenu::bind(
        std::ptr::null(),
        crate::RunOrdinal::new(0),
        &declaration,
        &menu_scope,
        &transaction_scope,
        crate::event::TransactionOrdinal::new(3),
    );
    let first = menu.next_capability().expect("first capability exists");
    let second = menu.next_capability().expect("second capability exists");
    assert_eq!(first.descriptor().name().as_str(), "first");
    let selected = menu
        .select(second, crate::CountedSelectionArbitration(4))
        .expect("menu-issued capability is accepted");
    assert_eq!(
        selected.ordinal().get(),
        1,
        "ordinal is projected only after selection"
    );
}

#[test]
fn operator_menu_rejects_capability_from_another_transaction() {
    let declaration = DeclaredPortfolio::<TestProblem>::new([OperatorDescriptor::new("only")])
        .expect("fixture declaration is valid");
    let first_menu_scope = super::menu::MenuScopeToken::new();
    let second_menu_scope = super::menu::MenuScopeToken::new();
    let first_scope = super::menu::TransactionScopeToken::new();
    let second_scope = super::menu::TransactionScopeToken::new();
    let mut first = OperatorMenu::bind(
        std::ptr::null(),
        crate::RunOrdinal::new(0),
        &declaration,
        &first_menu_scope,
        &first_scope,
        crate::event::TransactionOrdinal::new(1),
    );
    let mut second = OperatorMenu::bind(
        std::ptr::null(),
        crate::RunOrdinal::new(0),
        &declaration,
        &second_menu_scope,
        &second_scope,
        crate::event::TransactionOrdinal::new(1),
    );
    let capability = first.next_capability().expect("first capability exists");
    let _other_capability = second.next_capability().expect("second capability exists");
    let rejection = second
        .select(capability, crate::CountedSelectionArbitration(7))
        .expect_err("a capability cannot cross transaction menu bindings");
    assert!(matches!(
        rejection.cause(),
        OperatorSelectionError::MenuBindingMismatch { expected, observed, .. }
            if *expected == crate::TransactionOrdinal::new(1)
                && *observed == crate::TransactionOrdinal::new(1)
    ));
    assert_eq!(
        rejection.arbitration(),
        &crate::CountedSelectionArbitration(7)
    );
    assert_eq!(rejection.ordinal().get(), 0);
    assert_eq!(rejection.descriptor().name().as_str(), "only");
    let evidence = rejection.into_evidence(None);
    assert!(matches!(
        evidence.cause,
        OperatorSelectionError::MenuBindingMismatch { .. }
    ));
    assert_eq!(evidence.arbitration, crate::CountedSelectionArbitration(7));
    assert_eq!(evidence.selected.operator().as_str(), "only");
}

fn rejected_selection_facts(
    allowance: u64,
    arbitration: u64,
) -> crate::ProposalTerminalFacts<TestProblem> {
    let binding = crate::proposal::RunBinding::new(crate::RunOrdinal::new(9));
    let problem = TestProblem;
    let inventory = ();
    let state_key = ();
    let legal_menu = Vec::new();
    let root = || crate::proposal::ProposalRoot {
        binding: &binding,
        problem: &problem,
        inventory: &inventory,
        current_key: &state_key,
        menu: &legal_menu,
        state: crate::StateOrdinal::new(0),
    };
    let permit_binding = crate::work::WorkPermitBinding;
    let remaining = crate::PhaseWorkBudget::<crate::CountedWorkSpec>::from_components(
        crate::PhaseWorkBudgetComponents {
            selection: crate::CountedWork(allowance),
            realization: crate::CountedWork(1),
            repair_construction: crate::CountedWork(1),
            backend: crate::CountedWork(1),
            materialization: crate::CountedWork(1),
            evaluation: crate::CountedWork(1),
            validation: crate::CountedWork(1),
        },
    )
    .remaining();
    let crate::proposal::ProposalStep::Advanced(menu) =
        ProposalMenu::begin(root(), remaining, &permit_binding)
    else {
        panic!("selection allowance is available")
    };
    let rejection = OperatorSelectionRejectionEvidence {
        arbitration: crate::CountedSelectionArbitration(arbitration),
        cause: OperatorSelectionError::CapabilityNotIssued {
            ordinal: OperatorOrdinal(0),
            issued_count: 0,
        },
        selected: SelectedOperatorEvidence::new(
            OperatorOrdinal(0),
            OperatorName::new("rejected"),
            vec![OperatorName::new("rejected")],
            None,
        ),
    };
    menu.operator_selection_rejected(rejection)
        .into_facts(&root(), |()| crate::StateOrdinal::new(1))
}

#[test]
fn invalid_operator_capability_charges_arbitration_once_or_retains_accounting_rejection() {
    let charged = rejected_selection_facts(5, 2);
    let crate::ProposalTerminalFacts::OperatorSelectionRejected {
        receipt, remaining, ..
    } = charged
    else {
        panic!("valid arbitration work produces an executed rejection receipt")
    };
    assert!(matches!(
        receipt.selection().outcome(),
        crate::work::PhaseWorkOutcome::ExecutedUnavailable {
            used: crate::CountedWork(2),
            cause: crate::work::PhaseUnavailableCause::ProtocolRejected(
                crate::ProtocolRejection::InvalidOperatorCapability
            )
        }
    ));
    assert_eq!(remaining.selection(), &crate::CountedWork(3));

    let rejected = rejected_selection_facts(1, 2);
    let crate::ProposalTerminalFacts::OperatorSelectionAccountingRejected { accounting, .. } =
        rejected
    else {
        panic!("overspend retains the accounting rejection")
    };
    assert_eq!(accounting.remaining().selection(), &crate::CountedWork(1));
}

proptest! {
    #[test]
    fn valid_declarations_preserve_order_and_dense_projection(count in 1_usize..=32) {
        let descriptors: Vec<_> = (0..count)
            .map(|index| OperatorDescriptor::new(format!("operator-{index}")))
            .collect();
        let portfolio = DeclaredPortfolio::<TestProblem>::new(descriptors)
            .expect("generated names are nonempty and unique");

        for index in 0..count {
            prop_assert_eq!(
                portfolio.get(index).expect("generated descriptor").name().as_str(),
                format!("operator-{index}")
            );
            prop_assert_eq!(
                portfolio
                    .iter()
                    .nth(index)
                    .expect("generated ordinal")
                    .ordinal()
                    .get(),
                u32::try_from(index).expect("bounded generated index")
            );
        }
        prop_assert_eq!(portfolio.iter().count(), count);
    }
}
