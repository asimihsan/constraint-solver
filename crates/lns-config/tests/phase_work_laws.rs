// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Laws for explicit seven-phase configuration and runtime routing.

#![allow(
    clippy::expect_used,
    reason = "law fixtures fail loudly when their own values are invalid"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_lns::{CountedWork, CspProblem};
use constraint_solver_lns_config::{
    BackendAllowanceConfig, DestroyConfig, EvaluationAllowanceConfig, FreedConfig,
    MaterializationAllowanceConfig, PhaseWorkConfig, RealizationAllowanceConfig,
    RepairConstructionAllowanceConfig, SearchConfig, SelectionAllowanceConfig,
    ValidationAllowanceConfig,
};

fn nz(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).expect("law values are positive")
}

fn phase_work() -> PhaseWorkConfig {
    PhaseWorkConfig::builder()
        .selection(SelectionAllowanceConfig::new(nz(11)))
        .realization(RealizationAllowanceConfig::new(nz(22)))
        .repair_construction(RepairConstructionAllowanceConfig::new(nz(33)))
        .backend(BackendAllowanceConfig::new(nz(44)))
        .materialization(MaterializationAllowanceConfig::new(nz(55)))
        .evaluation(EvaluationAllowanceConfig {
            evaluations: nz(66),
            constraint_tests: nz(77),
            soft_objective_evaluations: nz(88),
        })
        .validation(ValidationAllowanceConfig {
            validations: nz(99),
            decisions: nz(111),
            constraint_tests: nz(122),
            soft_objective_evaluations: nz(133),
            evaluation_comparisons: nz(144),
        })
        .build()
}

fn config() -> SearchConfig {
    SearchConfig::builder()
        .budget_iterations(nz(2))
        .destroy(DestroyConfig::Fixed {
            size: NonZeroUsize::new(1).expect("law value is positive"),
        })
        .freed(FreedConfig::RandomK)
        .phase_work(phase_work())
        .build()
}

#[test]
fn every_named_allowance_reaches_its_own_runtime_slot() {
    let remaining = config().phase_work.to_budget().remaining();

    assert_eq!(remaining.selection(), &CountedWork(11));
    assert_eq!(remaining.realization(), &CountedWork(22));
    assert_eq!(remaining.repair_construction(), &CountedWork(33));
    assert_eq!(remaining.backend(), &CountedWork(44));
    assert_eq!(remaining.materialization(), &CountedWork(55));
    assert_eq!(remaining.evaluation().evaluations, 66);
    assert_eq!(remaining.evaluation().constraint_tests, 77);
    assert_eq!(remaining.evaluation().soft_objective_evaluations, 88);
    assert_eq!(remaining.validation().validations, 99);
    assert_eq!(remaining.validation().decisions, 111);
    assert_eq!(remaining.validation().constraint_tests, 122);
    assert_eq!(remaining.validation().soft_objective_evaluations, 133);
    assert_eq!(remaining.validation().evaluation_comparisons, 144);

    // A deliberately different declared inventory cannot affect any of the
    // configured limits: only the destroy fraction is inventory-dependent.
    let problem = CspProblem::<u8>::new();
    let resolved = config()
        .resolve(&problem)
        .expect("fixed destroy binds to empty input");
    assert_eq!(resolved.phase_work, config().phase_work.to_budget());
}

#[test]
fn the_phase_work_node_and_each_phase_are_required() {
    let missing_node = r#"
budget_iterations = 2
destroy = { Fixed = { size = 1 } }
freed = "RandomK"
"#;
    let error = toml::from_str::<SearchConfig>(missing_node)
        .expect_err("phase_work must not have a serde default");
    assert!(error.to_string().contains("phase_work"));

    let missing_phase = r#"
budget_iterations = 2
destroy = { Fixed = { size = 1 } }
freed = "RandomK"

[phase_work]
selection = 11
"#;
    let missing_phase_error = toml::from_str::<SearchConfig>(missing_phase)
        .expect_err("every phase allowance must be explicit");
    assert!(missing_phase_error.to_string().contains("realization"));
}

#[test]
fn zero_allowances_are_rejected_at_the_parse_boundary() {
    let document = r#"
budget_iterations = 2
destroy = { Fixed = { size = 1 } }
freed = "RandomK"

[phase_work]
selection = 0
realization = 22
repair_construction = 33
backend = 44
materialization = 55

[phase_work.evaluation]
evaluations = 66
constraint_tests = 77
soft_objective_evaluations = 88

[phase_work.validation]
validations = 99
decisions = 111
constraint_tests = 122
soft_objective_evaluations = 133
evaluation_comparisons = 144
"#;
    toml::from_str::<SearchConfig>(document)
        .expect_err("zero phase work cannot become a runtime allowance");
}
