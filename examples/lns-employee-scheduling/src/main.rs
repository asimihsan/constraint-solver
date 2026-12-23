// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Executable walkthrough: the two-week scheduling instance driven the
//! way an interactive product would drive it.
//!
//! The engine is advanced through split work grants — pause, read the
//! best-so-far schedule, grant more work — rather than one blocking
//! call: the driver owns time, the engine owns the search, and every
//! pause is a real checkpoint an application could render. The run
//! retains readable engine events throughout and ends with their derived
//! summary plus the final schedule table.
//!
//! The same public path extends naturally to an operator portfolio: declare
//! each scheduling operator once, let the engine arbitrate through the named
//! `portfolio-selection` stream, and inspect the selected operator plus the
//! composed selection work in the transaction evidence. A singleton portfolio
//! is a useful replay control because it consumes no arbitration draw and
//! preserves the member's selection work. When a stateful policy is supplied,
//! `SearchPolicyState` observes the one lifecycle stream exactly once in
//! destroy-then-portfolio order, including terminal events after pause/resume;
//! operators do not forward events themselves.
//!
//! Run `cargo run -p constraint-solver-example-lns-employee-scheduling
//! --bin portfolio_walkthrough` for the executable portfolio declaration,
//! policy-substitution, selected-operator, composed-work, and singleton
//! replay walkthrough.

use std::error::Error;
use std::io::{self, Write as _};
use std::num::{NonZeroU64, NonZeroUsize, TryFromIntError};

use constraint_solver_example_lns_employee_scheduling::{
    ArmOutcome, COMPARISON_BUDGET, DIVERSIFIED_HISTORY, Instance, Shift, comparison_arm,
    schedule_problem, two_week_instance,
};
use constraint_solver_lns::{
    AcceptanceOutcome, AcceptancePolicy, DeterministicRng, Evaluation as _, IterationGrant,
    LifecycleEvent, RetentionCapacity, RetentionPolicy, RunSequence, TransactionOutcome,
};
use constraint_solver_lns_config::{
    AcceptanceConfig, BackendAllowanceConfig, DeclaredAdvance, DestroyConfig,
    EvaluationAllowanceConfig, FreedConfig, HistoryLength, MaterializationAllowanceConfig,
    PhaseWorkConfig, RealizationAllowanceConfig, RepairConstructionAllowanceConfig, SearchConfig,
    SelectionAllowanceConfig, TerminationConfig, ValidationAllowanceConfig, solve_declared,
};

const SEED: u64 = 0;
const TOTAL_BUDGET: u64 = 4_000;
const GRANT_INSTALLMENT: u64 = 500;
const LATE_ACCEPTANCE_HISTORY: usize = 50;
const DESTROY_VARIABLES: usize = 8;
const RETAINED_EVENTS: usize = 64;
const PRODUCER_WORK: u64 = 1_000_000;
const EVALUATIONS: u64 = 10_000;
const CONSTRAINT_TESTS: u64 = 2_000_000;
const DECISIONS: u64 = 1_000_000;

const fn shift_cell(shift: Shift) -> &'static str {
    match shift {
        Shift::Off => "--",
        Shift::Early => "E ",
        Shift::Late => "L ",
        Shift::Night => "N ",
    }
}

fn nonzero(value: u64) -> Result<NonZeroU64, TryFromIntError> {
    NonZeroU64::try_from(value)
}

fn declared_search_config(history: NonZeroUsize) -> Result<SearchConfig, Box<dyn Error>> {
    let producer = nonzero(PRODUCER_WORK)?;
    Ok(SearchConfig::builder()
        .budget_iterations(nonzero(TOTAL_BUDGET)?)
        .destroy(DestroyConfig::Fixed {
            size: NonZeroUsize::try_from(DESTROY_VARIABLES)?,
        })
        .freed(FreedConfig::RelatedWalk)
        .phase_work(
            PhaseWorkConfig::builder()
                .selection(SelectionAllowanceConfig::new(producer))
                .realization(RealizationAllowanceConfig::new(producer))
                .repair_construction(RepairConstructionAllowanceConfig::new(producer))
                .backend(BackendAllowanceConfig::new(producer))
                .materialization(MaterializationAllowanceConfig::new(producer))
                .evaluation(EvaluationAllowanceConfig {
                    evaluations: nonzero(EVALUATIONS)?,
                    constraint_tests: nonzero(CONSTRAINT_TESTS)?,
                    soft_objective_evaluations: nonzero(EVALUATIONS)?,
                })
                .validation(ValidationAllowanceConfig {
                    validations: nonzero(EVALUATIONS)?,
                    decisions: nonzero(DECISIONS)?,
                    constraint_tests: nonzero(CONSTRAINT_TESTS)?,
                    soft_objective_evaluations: nonzero(EVALUATIONS)?,
                    evaluation_comparisons: nonzero(EVALUATIONS)?,
                })
                .build(),
        )
        .termination(TerminationConfig::Budget)
        .acceptance(AcceptanceConfig::LateAcceptance {
            history: HistoryLength::try_from(history.get())?,
        })
        .build())
}

fn print_schedule(
    out: &mut impl io::Write,
    instance: &Instance,
    state: &[Shift],
) -> Result<(), Box<dyn Error>> {
    write!(out, "{:>6}", "")?;
    for day in 0..instance.days {
        write!(out, " d{day:02}")?;
    }
    writeln!(out)?;
    for (employee, spec) in instance.employees.iter().enumerate() {
        write!(out, "{:>6}", spec.name)?;
        for day in 0..instance.days {
            write!(out, "  {}", shift_cell(state[instance.slot(employee, day)]))?;
        }
        writeln!(out)?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let stdout = io::stdout();
    let mut out = stdout.lock();

    let instance = two_week_instance();
    let root = DeterministicRng::new(SEED);

    let installment = NonZeroU64::new(GRANT_INSTALLMENT).ok_or("grants must be non-zero")?;
    let history = NonZeroUsize::new(LATE_ACCEPTANCE_HISTORY).ok_or("history must be non-zero")?;
    let retention = RetentionPolicy::Bounded(RetentionCapacity::try_from(RETAINED_EVENTS)?);
    let mut runs = RunSequence::new();
    let mut run = solve_declared()
        .config(declared_search_config(history)?)
        .problem(schedule_problem(&instance))
        .retention(retention)
        .rng(&root)
        .runs(&mut runs)
        .call()?;

    writeln!(
        out,
        "driving the two-week schedule in {GRANT_INSTALLMENT}-iteration grants \
         (budget {TOTAL_BUDGET}, late acceptance, history {LATE_ACCEPTANCE_HISTORY}):",
    )?;
    let report = loop {
        match run.advance(IterationGrant::iterations(installment)) {
            DeclaredAdvance::Terminal(report) => break report,
            DeclaredAdvance::Paused(paused) => {
                let best = paused.best();
                writeln!(
                    out,
                    "  paused at iteration {:>4}: best violations {:>2}, \
                     worst overshoot {}, unmet preferences {} — granting more work",
                    paused.iterations(),
                    best.evaluation().score().violations().get(),
                    best.evaluation().score().quality().worst_overshoot,
                    best.evaluation().score().quality().preference_violations,
                )?;
                run = paused;
            }
        }
    };

    let retention_summary = report.recorder().summary();
    let mut retained_decided = 0_u64;
    let mut new_best = 0_u64;
    for event in report.recorder().events() {
        let LifecycleEvent::Transaction(transaction) = event else {
            continue;
        };
        if let TransactionOutcome::Decided(decision) = &transaction.outcome {
            retained_decided += 1;
            new_best += u64::from(decision.acceptance == AcceptanceOutcome::NewBest);
        }
    }
    let best = report.best.evaluation();
    writeln!(
        out,
        "\nterminal after {} iterations: best violations {}, worst overshoot {}, \
         unmet preferences {}",
        report.iterations,
        best.score().violations().get(),
        best.score().quality().worst_overshoot,
        best.score().quality().preference_violations,
    )?;
    writeln!(
        out,
        "bounded readable evidence: observed {}, retained {}, omitted {}; \
         retained tail has {retained_decided} decided iterations ({new_best} new bests)",
        retention_summary.observed, retention_summary.retained, retention_summary.omitted,
    )?;
    writeln!(out, "\nthe best schedule found:")?;
    print_schedule(&mut out, &instance, report.best.state())?;
    print_three_way(&mut out, history)?;
    Ok(())
}

/// Folds one pairwise comparison into a (wins, ties, losses) record.
fn tally(ordering: std::cmp::Ordering, counters: &mut (u32, u32, u32)) {
    match ordering {
        std::cmp::Ordering::Less => counters.0 += 1,
        std::cmp::Ordering::Equal => counters.1 += 1,
        std::cmp::Ordering::Greater => counters.2 += 1,
    }
}

/// The acceptance comparison on shared seeds, starts, and budgets:
/// greedy, late acceptance, and the diversified variant — this
/// quality-bearing landscape is where the three measurably separate.
fn print_three_way(out: &mut impl io::Write, history: NonZeroUsize) -> Result<(), Box<dyn Error>> {
    let short =
        NonZeroUsize::new(DIVERSIFIED_HISTORY).ok_or("the diversified history must be non-zero")?;
    writeln!(
        out,
        "\nacceptance three-way on shared seeds and starts \
         (2000 iterations, v = violations, o = worst overshoot, p = unmet preferences):",
    )?;
    let mut late_record = (0_u32, 0_u32, 0_u32);
    let mut diversified_record = (0_u32, 0_u32, 0_u32);
    let mut late_non_improving = (0_u64, 0_u64);
    let mut diversified_non_improving = (0_u64, 0_u64);
    for seed in 0..10 {
        let greedy = comparison_arm(seed, AcceptancePolicy::greedy(), COMPARISON_BUDGET);
        let late = comparison_arm(
            seed,
            AcceptancePolicy::late_acceptance(history),
            COMPARISON_BUDGET,
        );
        let diversified = comparison_arm(
            seed,
            AcceptancePolicy::diversified_late_acceptance(short),
            COMPARISON_BUDGET,
        );
        // The score IS the ranking: feasibility first, then the declared
        // quality in field order — nothing re-derived here.
        tally(late.score.cmp(&greedy.score), &mut late_record);
        tally(diversified.score.cmp(&late.score), &mut diversified_record);
        late_non_improving.0 += late.accepted_non_improving;
        late_non_improving.1 += late.decided;
        diversified_non_improving.0 += diversified.accepted_non_improving;
        diversified_non_improving.1 += diversified.decided;
        let cells = |outcome: &ArmOutcome| {
            (
                outcome.score.violations().get(),
                outcome.score.quality().worst_overshoot,
                outcome.score.quality().preference_violations,
            )
        };
        let (greedy_v, greedy_o, greedy_p) = cells(&greedy);
        let (late_v, late_o, late_p) = cells(&late);
        let (div_v, div_o, div_p) = cells(&diversified);
        writeln!(
            out,
            "  seed {seed}: greedy v{greedy_v} o{greedy_o} p{greedy_p}  \
             late v{late_v} o{late_o} p{late_p}  \
             diversified v{div_v} o{div_o} p{div_p}",
        )?;
    }
    writeln!(
        out,
        "late acceptance vs greedy: {} wins / {} ties / {} losses \
         — sideways and history-admitted moves walk the preference plateaus greedy cannot.",
        late_record.0, late_record.1, late_record.2,
    )?;
    writeln!(
        out,
        "diversified vs late acceptance: {} wins / {} ties / \
         {} losses at this budget. Diversified acceptance admitted \
         {} non-improving candidates across {} decisions (late acceptance: {} of {}). \
         These denominators prevent interpreting a lower failure count alone as better search.",
        diversified_record.0,
        diversified_record.1,
        diversified_record.2,
        diversified_non_improving.0,
        diversified_non_improving.1,
        late_non_improving.0,
        late_non_improving.1,
    )?;
    Ok(())
}
