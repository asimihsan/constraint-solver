// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

pub(in crate::portfolio) enum Corruption {
    Run,
    Portfolio,
    Menu,
    Transaction,
    TransactionScope,
    Descriptor,
    CapabilityNotIssued,
}

pub(in crate::portfolio) fn reject<P: Problem>(
    declaration: &DeclaredPortfolio<P>,
    alternative: &DeclaredPortfolio<P>,
    corruption: Corruption,
) -> OperatorSelectionError {
    let menu_scope = MenuScopeToken::new();
    let foreign_menu_scope = MenuScopeToken::new();
    let transaction_scope = TransactionScopeToken::new();
    let foreign_transaction_scope = TransactionScopeToken::new();
    let run = ptr::from_ref(&menu_scope).cast();
    let mut menu = OperatorMenu::bind(
        run,
        RunOrdinal::new(4),
        declaration,
        &menu_scope,
        &transaction_scope,
        TransactionOrdinal::new(7),
    );
    let mut capability = menu
        .next_capability()
        .expect("test declaration is nonempty");
    match corruption {
        Corruption::Run => {
            capability.run = ptr::from_ref(&foreign_menu_scope).cast();
            capability.run_ordinal = RunOrdinal::new(5);
        }
        Corruption::Portfolio => capability.portfolio = alternative,
        Corruption::Menu => capability.menu = ptr::from_ref(&foreign_menu_scope).cast(),
        Corruption::Transaction => capability.transaction = TransactionOrdinal::new(8),
        Corruption::TransactionScope => {
            capability.transaction_scope = &foreign_transaction_scope;
        }
        Corruption::Descriptor => {
            capability.descriptor = alternative.get(0).expect("alternative is nonempty");
        }
        Corruption::CapabilityNotIssued => menu.next = 0,
    }
    menu.select(capability, ())
        .expect_err("corrupted private binding must fail closed")
        .cause
}
