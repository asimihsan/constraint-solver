// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed, test-only facts about the exact finite-domain backend surface.
//!
//! This audits the portable finite-domain backend boundary only. It describes no
//! consumer's model, which is the point: a capability matrix asserted through one
//! consumer's problem proves what that problem happens to need, not what the
//! backend offers.
//!
#![allow(
    dead_code,
    unreachable_pub,
    clippy::panic,
    reason = "this support module is included by separate native and Wasm integration crates, which use different subsets of it; a missing audit fact is a test-authoring error with no caller to return it to"
)]

use constraint_solver_core::{
    BackendCapabilities, BudgetKind, CapabilityFeature, ConstraintBackend as _, CpConstraint,
    CpModel, CpSolveBudget, CpSolveStatus, CpVariable, EntityId, SmallFiniteDomainBackend,
    StatusFamily,
};
use constraint_solver_pumpkin_backend::PumpkinBackend;

/// One question recorded by the exact finite-domain capability audit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExactAuditCapability {
    FiniteDomainExact,
    Assumptions,
    UnsatCores,
    ExactConsumedWorkCounter,
    Budget(BudgetKind),
    Status(StatusFamily),
    #[cfg(target_arch = "wasm32")]
    WasmRuntime,
}

/// A deliberately conservative capability disposition.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExactAuditDisposition {
    Supported,
    UnsupportedCapability,
}

/// One typed capability fact for a named backend.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExactAuditFact {
    pub capability: ExactAuditCapability,
    pub disposition: ExactAuditDisposition,
}

/// The named, typed finite-domain capability matrix.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExactCapabilityMatrix {
    pub backend: String,
    pub facts: Vec<ExactAuditFact>,
}

/// Returns the finite-domain facts exposed by one backend's public capability API.
#[must_use]
pub fn exact_backend_matrix(capabilities: &BackendCapabilities) -> ExactCapabilityMatrix {
    let mut facts = vec![
        feature_fact(
            capabilities,
            ExactAuditCapability::FiniteDomainExact,
            CapabilityFeature::FiniteDomainVariables,
        ),
        feature_fact(
            capabilities,
            ExactAuditCapability::Assumptions,
            CapabilityFeature::Assumptions,
        ),
        feature_fact(
            capabilities,
            ExactAuditCapability::UnsatCores,
            CapabilityFeature::UnsatCores,
        ),
        feature_fact(
            capabilities,
            ExactAuditCapability::ExactConsumedWorkCounter,
            CapabilityFeature::AssignmentCountEvidence,
        ),
    ];
    for budget in [
        BudgetKind::Unbounded,
        BudgetKind::AssignmentLimit,
        // Deliberately not `SplitSearchCycleLimit`: Pumpkin's termination hook
        // is one counter and cannot distinguish branching from propagation
        // polls, so it refuses a split limit at solve time and must not
        // advertise one.
        BudgetKind::SearchCycleLimit,
        BudgetKind::TimeLimit,
    ] {
        facts.push(ExactAuditFact {
            capability: ExactAuditCapability::Budget(budget),
            disposition: disposition(capabilities.budgets.contains(&budget)),
        });
    }
    for status in [
        StatusFamily::Optimal,
        StatusFamily::Feasible,
        StatusFamily::Infeasible,
        StatusFamily::Unknown,
        StatusFamily::Unsupported,
    ] {
        facts.push(ExactAuditFact {
            capability: ExactAuditCapability::Status(status),
            disposition: disposition(capabilities.status_families.contains(&status)),
        });
    }
    ExactCapabilityMatrix {
        backend: capabilities.backend.clone(),
        facts,
    }
}

/// Adds the runtime smoke fact only after the caller's WASM test ran.
#[must_use]
#[cfg(target_arch = "wasm32")]
pub fn with_wasm_runtime(mut matrix: ExactCapabilityMatrix) -> ExactCapabilityMatrix {
    matrix.facts.push(ExactAuditFact {
        capability: ExactAuditCapability::WasmRuntime,
        disposition: ExactAuditDisposition::Supported,
    });
    matrix
}

#[must_use]
pub fn tiny_exact_model() -> CpModel {
    CpModel::new("exact-capability-smoke")
        .with_variable(CpVariable::new("x", vec![0, 1]))
        .with_constraint(CpConstraint::EqualsConstant {
            variable: EntityId::from("x"),
            value: 1,
        })
}

pub fn assert_capability_dispositions() {
    let small = exact_backend_matrix(&SmallFiniteDomainBackend.capabilities());
    assert_eq!(
        small.backend, "small-finite-domain",
        "the audit names backends by their own capability report, not by a test-side label"
    );
    assert_supported(&small.facts, ExactAuditCapability::FiniteDomainExact);
    assert_supported(&small.facts, ExactAuditCapability::ExactConsumedWorkCounter);
    assert_unsupported(&small.facts, ExactAuditCapability::Assumptions);
    assert_unsupported(&small.facts, ExactAuditCapability::UnsatCores);
    assert_supported(
        &small.facts,
        ExactAuditCapability::Budget(BudgetKind::AssignmentLimit),
    );
    assert_unsupported(
        &small.facts,
        ExactAuditCapability::Budget(BudgetKind::SearchCycleLimit),
    );

    let pumpkin = exact_backend_matrix(&PumpkinBackend.capabilities());
    assert_eq!(
        pumpkin.backend, "pumpkin",
        "the audit names backends by their own capability report, not by a test-side label"
    );
    assert_supported(&pumpkin.facts, ExactAuditCapability::FiniteDomainExact);
    assert_unsupported(
        &pumpkin.facts,
        ExactAuditCapability::ExactConsumedWorkCounter,
    );
    assert_unsupported(&pumpkin.facts, ExactAuditCapability::Assumptions);
    assert_unsupported(&pumpkin.facts, ExactAuditCapability::UnsatCores);
    assert_supported(
        &pumpkin.facts,
        ExactAuditCapability::Budget(BudgetKind::SearchCycleLimit),
    );
    assert_unsupported(
        &pumpkin.facts,
        ExactAuditCapability::Budget(BudgetKind::AssignmentLimit),
    );
    for status in [
        StatusFamily::Optimal,
        StatusFamily::Feasible,
        StatusFamily::Infeasible,
        StatusFamily::Unknown,
        StatusFamily::Unsupported,
    ] {
        assert_supported(&pumpkin.facts, ExactAuditCapability::Status(status));
    }
}

pub fn assert_tiny_exact_smoke() {
    let model = tiny_exact_model();
    let small = SmallFiniteDomainBackend.solve(&model, CpSolveBudget::unbounded());
    assert_eq!(
        small.status(),
        CpSolveStatus::Optimal,
        "a one-variable model pinned to a single value is exactly solvable"
    );
    assert_eq!(
        small.assignments_visited(),
        Some(2),
        "this backend declares AssignmentCountEvidence, so it must report the count it visited"
    );
    assert_eq!(
        small
            .assignment()
            .as_ref()
            .and_then(|assignment| assignment.get("x")),
        Some(1),
        "the only feasible assignment is the constrained value"
    );

    let pumpkin = PumpkinBackend.solve(&model, CpSolveBudget::unbounded());
    assert_eq!(
        pumpkin.status(),
        CpSolveStatus::Optimal,
        "both backends must agree on the status of an exactly solvable model"
    );
    assert_eq!(
        pumpkin.assignments_visited(),
        None,
        "this backend does not declare AssignmentCountEvidence, so it must not invent a count"
    );
    assert_eq!(
        pumpkin
            .assignment()
            .as_ref()
            .and_then(|assignment| assignment.get("x")),
        Some(1),
        "both backends must agree on the only feasible assignment"
    );
}

fn feature_fact(
    capabilities: &BackendCapabilities,
    capability: ExactAuditCapability,
    feature: CapabilityFeature,
) -> ExactAuditFact {
    ExactAuditFact {
        capability,
        disposition: disposition(capabilities.supports_feature(feature)),
    }
}

const fn disposition(supported: bool) -> ExactAuditDisposition {
    if supported {
        ExactAuditDisposition::Supported
    } else {
        ExactAuditDisposition::UnsupportedCapability
    }
}

fn assert_supported(facts: &[ExactAuditFact], capability: ExactAuditCapability) {
    assert_eq!(
        disposition_for(facts, capability),
        ExactAuditDisposition::Supported,
        "expected {capability:?} to be supported"
    );
}

fn assert_unsupported(facts: &[ExactAuditFact], capability: ExactAuditCapability) {
    assert_eq!(
        disposition_for(facts, capability),
        ExactAuditDisposition::UnsupportedCapability,
        "expected {capability:?} to be an explicit unsupported capability"
    );
}

fn disposition_for(
    facts: &[ExactAuditFact],
    capability: ExactAuditCapability,
) -> ExactAuditDisposition {
    let Some(fact) = facts.iter().find(|fact| fact.capability == capability) else {
        panic!("missing audit fact for {capability:?}")
    };
    fact.disposition
}
