// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Independent laws for the open generic seven-phase work ledger.

#![allow(
    clippy::expect_used,
    reason = "law fixtures diagnose their own invalidity"
)]

use constraint_solver_lns::work::{
    BackendSlot, CheckedPhaseWorkReplay, EvaluationSlot, ExecutionDisposition, MaterializationSlot,
    PhaseAccountingError, PhaseAllowanceExceeded, PhaseKind, PhaseSpec, PhaseUnavailableCause,
    PhaseWork, PhaseWorkBudget, PhaseWorkBudgetComponents, PhaseWorkComponents, PhaseWorkOutcome,
    PhaseWorkVector, RealizationSlot, RepairConstructionSlot, SelectionCompositionError,
    SelectionCompositionResult, SelectionSlot, SelectionSpec, ValidationSlot, WorkAccountingError,
    WorkPhaseReport, WorkSpec, WorkVectorStructureError, checked_phase_allowance,
};
use proptest::prelude::*;

#[derive(Clone, Debug, Eq, PartialEq)]
struct TestFailure {
    operation: String,
    operand: Vec<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TestPrecondition {
    entity: String,
    blockers: Vec<u64>,
}

type TestAccountingError<A> = PhaseAllowanceExceeded<A, A>;

macro_rules! scalar_component {
    ($units:ident, $phase:ident, $slot:ty) => {
        #[derive(Clone, Debug, Eq, PartialEq)]
        struct $units(u64);
        #[derive(Clone, Debug, Eq, PartialEq)]
        struct $phase;
        impl PhaseSpec<$slot> for $phase {
            type Allowance = $units;
            type Used = $units;
            type Failure = TestFailure;
            type AccountingError = TestAccountingError<$units>;
            type Precondition = TestPrecondition;

            fn checked_remaining(
                allowance: &Self::Allowance,
                used: &Self::Used,
            ) -> Result<Self::Allowance, Self::AccountingError> {
                checked_phase_allowance(allowance, used, || {
                    allowance.0.checked_sub(used.0).map($units)
                })
            }

            fn allowance_exhausted(allowance: &Self::Allowance) -> bool {
                allowance.0 == 0
            }
        }
    };
}

scalar_component!(SelectionUnits, TestSelection, SelectionSlot);
scalar_component!(RealizationUnits, TestRealization, RealizationSlot);
scalar_component!(RepairUnits, TestRepair, RepairConstructionSlot);
scalar_component!(EvaluationUnits, TestEvaluation, EvaluationSlot);
scalar_component!(ValidationUnits, TestValidation, ValidationSlot);

#[derive(Clone, Debug, Eq, PartialEq)]
struct SelectionArbitrationUnits(u64);

#[derive(Clone, Debug, Eq, PartialEq)]
struct SelectionCompositionCause;

impl SelectionSpec for TestSelection {
    type ArbitrationUsed = SelectionArbitrationUnits;
    type CompositionCause = SelectionCompositionCause;

    fn singleton_arbitration() -> Self::ArbitrationUsed {
        SelectionArbitrationUnits(0)
    }

    fn arbitration_only(arbitration: Self::ArbitrationUsed) -> Self::Used {
        SelectionUnits(arbitration.0)
    }

    fn compose(
        arbitration: Self::ArbitrationUsed,
        member: Self::Used,
    ) -> SelectionCompositionResult<Self> {
        arbitration
            .0
            .checked_add(member.0)
            .map(SelectionUnits)
            .ok_or(SelectionCompositionError {
                arbitration,
                member,
                cause: SelectionCompositionCause,
            })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BackendSearch {
    candidates: u64,
    restarts: u64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
struct TestBackend;

impl PhaseSpec<BackendSlot> for TestBackend {
    type Allowance = BackendSearch;
    type Used = BackendSearch;
    type Failure = TestFailure;
    type AccountingError = TestAccountingError<BackendSearch>;
    type Precondition = TestPrecondition;

    fn checked_remaining(
        allowance: &Self::Allowance,
        used: &Self::Used,
    ) -> Result<Self::Allowance, Self::AccountingError> {
        checked_phase_allowance(allowance, used, || {
            Some(BackendSearch {
                candidates: allowance.candidates.checked_sub(used.candidates)?,
                restarts: allowance.restarts.checked_sub(used.restarts)?,
            })
        })
    }

    fn allowance_exhausted(allowance: &Self::Allowance) -> bool {
        allowance.candidates == 0 || allowance.restarts == 0
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct MaterializationWork {
    writes: u64,
    changed_values: u64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
struct TestMaterialization;

impl PhaseSpec<MaterializationSlot> for TestMaterialization {
    type Allowance = MaterializationWork;
    type Used = MaterializationWork;
    type Failure = TestFailure;
    type AccountingError = TestAccountingError<MaterializationWork>;
    type Precondition = TestPrecondition;

    fn checked_remaining(
        allowance: &Self::Allowance,
        used: &Self::Used,
    ) -> Result<Self::Allowance, Self::AccountingError> {
        checked_phase_allowance(allowance, used, || {
            Some(MaterializationWork {
                writes: allowance.writes.checked_sub(used.writes)?,
                changed_values: allowance.changed_values.checked_sub(used.changed_values)?,
            })
        })
    }

    fn allowance_exhausted(allowance: &Self::Allowance) -> bool {
        allowance.writes == 0 || allowance.changed_values == 0
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TestWorkSpec;
impl WorkSpec for TestWorkSpec {
    type Selection = TestSelection;
    type Realization = TestRealization;
    type RepairConstruction = TestRepair;
    type Backend = TestBackend;
    type Materialization = TestMaterialization;
    type Evaluation = TestEvaluation;
    type Validation = TestValidation;
}

type Budget = PhaseWorkBudget<TestWorkSpec>;
type Vector = PhaseWorkVector<TestWorkSpec>;
type SelectionReport = PhaseWork<TestSelection, SelectionSlot>;
type RealizationReport = PhaseWork<TestRealization, RealizationSlot>;
type RepairReport = PhaseWork<TestRepair, RepairConstructionSlot>;
type BackendReport = PhaseWork<TestBackend, BackendSlot>;
type MaterializationReport = PhaseWork<TestMaterialization, MaterializationSlot>;
type EvaluationReport = PhaseWork<TestEvaluation, EvaluationSlot>;
type ValidationReport = PhaseWork<TestValidation, ValidationSlot>;

#[path = "phase_work_laws/exhausted_support.rs"]
mod exhausted_support;
use exhausted_support::{
    blocked_backend, blocked_evaluation, blocked_materialization, blocked_realization,
    blocked_selection, completed_backend, completed_evaluation, completed_materialization,
    completed_realization, completed_repair, completed_selection,
};

fn budget(values: [u64; 9]) -> Budget {
    Budget::from_components(PhaseWorkBudgetComponents {
        selection: SelectionUnits(values[0]),
        realization: RealizationUnits(values[1]),
        repair_construction: RepairUnits(values[2]),
        backend: BackendSearch {
            candidates: values[3],
            restarts: values[4],
        },
        materialization: MaterializationWork {
            writes: values[5],
            changed_values: values[6],
        },
        evaluation: EvaluationUnits(values[7]),
        validation: ValidationUnits(values[8]),
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "the fixture mirrors the seven named phase endpoints"
)]
fn vector_with(
    selection: SelectionReport,
    realization: RealizationReport,
    repair_construction: RepairReport,
    backend: BackendReport,
    materialization: MaterializationReport,
    evaluation: EvaluationReport,
    validation: ValidationReport,
) -> Vector {
    Vector::try_from_components(PhaseWorkComponents {
        selection,
        realization,
        repair_construction,
        backend,
        materialization,
        evaluation,
        validation,
    })
    .expect("fixture phase suffix is structurally valid")
}

#[derive(Clone, Copy)]
enum ExhaustionFixture {
    Exact,
    Executed,
}

fn exhausted_report<P, S>(
    fixture: ExhaustionFixture,
    allowance: P::Allowance,
    used: P::Used,
    failure: P::Failure,
) -> PhaseWork<P, S>
where
    S: constraint_solver_lns::work::PhaseSlot,
    P: PhaseSpec<S>,
{
    match fixture {
        ExhaustionFixture::Exact => {
            PhaseWork::decode_unavailable(allowance, PhaseUnavailableCause::AllowanceExhausted)
        }
        ExhaustionFixture::Executed => PhaseWork::decode_failed(allowance, used, failure),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "the seven explicit heterogeneous vectors keep each blocked suffix readable"
)]
fn exhausted_vector(phase: PhaseKind, fixture: ExhaustionFixture) -> Vector {
    match phase {
        PhaseKind::Selection => vector_with(
            exhausted_report(
                fixture,
                SelectionUnits(0),
                SelectionUnits(0),
                TestFailure {
                    operation: "exhausted".into(),
                    operand: vec![],
                },
            ),
            blocked_selection(),
            PhaseWork::decode_unavailable(
                RepairUnits(3),
                PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
            ),
            PhaseWork::decode_unavailable(
                BackendSearch {
                    candidates: 3,
                    restarts: 3,
                },
                PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
            ),
            PhaseWork::decode_unavailable(
                MaterializationWork {
                    writes: 3,
                    changed_values: 3,
                },
                PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
            ),
            PhaseWork::decode_unavailable(
                EvaluationUnits(3),
                PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
            ),
            PhaseWork::decode_unavailable(
                ValidationUnits(3),
                PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
            ),
        ),
        PhaseKind::Realization => vector_with(
            completed_selection(),
            exhausted_report(
                fixture,
                RealizationUnits(0),
                RealizationUnits(0),
                TestFailure {
                    operation: "exhausted".into(),
                    operand: vec![],
                },
            ),
            blocked_realization(),
            PhaseWork::decode_unavailable(
                BackendSearch {
                    candidates: 3,
                    restarts: 3,
                },
                PhaseUnavailableCause::BlockedBy(PhaseKind::Realization),
            ),
            PhaseWork::decode_unavailable(
                MaterializationWork {
                    writes: 3,
                    changed_values: 3,
                },
                PhaseUnavailableCause::BlockedBy(PhaseKind::Realization),
            ),
            PhaseWork::decode_unavailable(
                EvaluationUnits(3),
                PhaseUnavailableCause::BlockedBy(PhaseKind::Realization),
            ),
            PhaseWork::decode_unavailable(
                ValidationUnits(3),
                PhaseUnavailableCause::BlockedBy(PhaseKind::Realization),
            ),
        ),
        PhaseKind::RepairConstruction => vector_with(
            completed_selection(),
            completed_realization(),
            exhausted_report(
                fixture,
                RepairUnits(0),
                RepairUnits(0),
                TestFailure {
                    operation: "exhausted".into(),
                    operand: vec![],
                },
            ),
            PhaseWork::decode_unavailable(
                BackendSearch {
                    candidates: 3,
                    restarts: 3,
                },
                PhaseUnavailableCause::BlockedBy(PhaseKind::RepairConstruction),
            ),
            PhaseWork::decode_unavailable(
                MaterializationWork {
                    writes: 3,
                    changed_values: 3,
                },
                PhaseUnavailableCause::BlockedBy(PhaseKind::RepairConstruction),
            ),
            PhaseWork::decode_unavailable(
                EvaluationUnits(3),
                PhaseUnavailableCause::BlockedBy(PhaseKind::RepairConstruction),
            ),
            PhaseWork::decode_unavailable(
                ValidationUnits(3),
                PhaseUnavailableCause::BlockedBy(PhaseKind::RepairConstruction),
            ),
        ),
        PhaseKind::Backend => vector_with(
            completed_selection(),
            completed_realization(),
            completed_repair(),
            exhausted_report(
                fixture,
                BackendSearch {
                    candidates: 0,
                    restarts: 0,
                },
                BackendSearch {
                    candidates: 0,
                    restarts: 0,
                },
                TestFailure {
                    operation: "exhausted".into(),
                    operand: vec![],
                },
            ),
            blocked_backend(),
            PhaseWork::decode_unavailable(
                EvaluationUnits(3),
                PhaseUnavailableCause::BlockedBy(PhaseKind::Backend),
            ),
            PhaseWork::decode_unavailable(
                ValidationUnits(3),
                PhaseUnavailableCause::BlockedBy(PhaseKind::Backend),
            ),
        ),
        PhaseKind::Materialization => vector_with(
            completed_selection(),
            completed_realization(),
            completed_repair(),
            completed_backend(),
            exhausted_report(
                fixture,
                MaterializationWork {
                    writes: 0,
                    changed_values: 0,
                },
                MaterializationWork {
                    writes: 0,
                    changed_values: 0,
                },
                TestFailure {
                    operation: "exhausted".into(),
                    operand: vec![],
                },
            ),
            blocked_materialization(),
            PhaseWork::decode_unavailable(
                ValidationUnits(3),
                PhaseUnavailableCause::BlockedBy(PhaseKind::Materialization),
            ),
        ),
        PhaseKind::Evaluation => vector_with(
            completed_selection(),
            completed_realization(),
            completed_repair(),
            completed_backend(),
            completed_materialization(),
            exhausted_report(
                fixture,
                EvaluationUnits(0),
                EvaluationUnits(0),
                TestFailure {
                    operation: "exhausted".into(),
                    operand: vec![],
                },
            ),
            blocked_evaluation(),
        ),
        PhaseKind::Validation => vector_with(
            completed_selection(),
            completed_realization(),
            completed_repair(),
            completed_backend(),
            completed_materialization(),
            completed_evaluation(),
            exhausted_report(
                fixture,
                ValidationUnits(0),
                ValidationUnits(0),
                TestFailure {
                    operation: "exhausted".into(),
                    operand: vec![],
                },
            ),
        ),
    }
}

#[path = "phase_work_laws/accounting.rs"]
mod accounting;
#[path = "phase_work_laws/conservation.rs"]
mod conservation;
#[path = "phase_work_laws/failures.rs"]
mod failures;
#[path = "phase_work_laws/structure.rs"]
mod structure;
