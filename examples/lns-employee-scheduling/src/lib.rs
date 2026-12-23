// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Employee scheduling as a declared constraint-satisfaction problem
//! with a declared two-term objective.
//!
//! The declaration follows the nurse-rostering formulation of the
//! scheduling literature: one variable per (employee, day) holding a
//! shift kind (including `Off`), per-employee availability as the
//! variable's domain, minimum coverage per (day, shift) as one n-ary
//! constraint over the day's whole column, forbidden shift successions
//! as consecutive-day pairs, and a maximum run of consecutive working
//! days as a sliding window per employee. The quality is lexicographic:
//! the worst coverage overshoot (fairness — minimize the most
//! overstaffed slot) strictly dominates the count of unhonored
//! preference requests; the field order of [`ScheduleQuality`] is the
//! preference, through derived `Ord`.
//!
//! [`ScheduleProblem`] then presents that declaration through the full LNS v2
//! boundary. Its walkthrough keeps a selected employee/day request distinct
//! from the dependency-expanded cells that may be repaired and from the one
//! shift that actually changes.

mod checker;
mod generated;
mod lns_v2;

pub use checker::{ScheduleCheck, ScheduleFailure, check_schedule};
pub use generated::{
    Bounds, FamilySplit, GeneratedInstance, InstanceFamily, ScheduleGeneratorSpec, SpecError,
};

pub use lns_v2::{
    BackendPhase, EvaluationPhase, MaterializationPhase, RealizationPhase, RepairConstructionPhase,
    ScheduleAllowance, ScheduleCandidate, ScheduleCell, ScheduleEvaluationAllowance,
    ScheduleEvaluationUsed, ScheduleEvidenceRecorder, ScheduleInventory, SchedulePhaseFailure,
    SchedulePrecondition, ScheduleProblem, ScheduleProposer, ScheduleRealizationError,
    ScheduleRequest, ScheduleRunEvidence, ScheduleSelectionArbitrationUsed,
    ScheduleSelectionCompositionCause, ScheduleSelectionCompositionError, ScheduleUsed,
    ScheduleValidationAllowance, ScheduleValidationError, ScheduleValidationUsed, ScheduleWorkSpec,
    SelectionPhase, SingleCellScheduleProposer, ValidationPhase, phase_work_budget,
};

use constraint_solver_lns::{CspProblem, VariableId};

/// One assignment for one (employee, day): a working shift or a day off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Shift {
    /// Not working this day. Always available.
    Off,
    /// The early shift.
    Early,
    /// The late shift.
    Late,
    /// The night shift.
    Night,
}

/// The working shifts, in declaration order (excludes [`Shift::Off`]).
pub const WORKING_SHIFTS: [Shift; 3] = [Shift::Early, Shift::Late, Shift::Night];

/// The declared quality: the worst coverage overshoot strictly
/// dominates unhonored preferences — the field order is the preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ScheduleQuality {
    /// The largest staffing above minimum over all (day, shift) slots.
    pub worst_overshoot: u32,
    /// How many preference requests the assignment does not honor.
    pub preference_violations: u32,
}

/// One employee: which working shifts they can take per day, and which
/// (day, shift) assignments they ask for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Employee {
    /// Display name for runner output.
    pub name: &'static str,
    /// Working shifts this employee can take at all ([`Shift::Off`] is
    /// always available and never listed here).
    pub can_work: Vec<Shift>,
    /// Preference requests as (day, wanted shift); a request for a
    /// shift the employee cannot work is a declaration error.
    pub requests: Vec<(u32, Shift)>,
}

/// One scheduling instance.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Instance {
    /// The planning horizon in days.
    pub days: u32,
    /// The staff.
    pub employees: Vec<Employee>,
    /// Minimum staffing per working shift, indexed like
    /// [`WORKING_SHIFTS`].
    pub coverage_minimums: [u32; 3],
    /// The longest permitted run of consecutive working days.
    pub max_consecutive_workdays: u32,
    /// Forbidden successions: (today's shift, tomorrow's shift) pairs
    /// that may not occur on consecutive days for one employee.
    pub forbidden_successions: Vec<(Shift, Shift)>,
}

impl Instance {
    /// The variable slot of one (employee, day), employee-major.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "planning horizons fit a usize on every supported target"
    )]
    pub fn slot(&self, employee: usize, day: u32) -> usize {
        assert!(
            employee < self.employees.len() && day < self.days,
            "a slot lookup must name a real (employee, day); silent \
             arithmetic would alias another employee's cell"
        );
        let horizon = usize::try_from(self.days).expect("the horizon fits a usize");
        let day_index = usize::try_from(day).expect("a day index fits a usize");
        employee * horizon + day_index
    }
}

/// Declares the instance as a quality-bearing [`CspProblem`].
///
/// Variables are declared in one batch per employee (the availability
/// domain differs per employee), employee-major. Constraints: one
/// coverage constraint per (day, working shift) whose scope is the whole
/// day column; one forbidden-succession constraint per employee per
/// consecutive-day pair; one sliding-window constraint per employee per
/// window of `max_consecutive_workdays + 1` days. The declared objective
/// computes [`ScheduleQuality`] from the total assignment.
///
/// # Panics
///
/// Panics when an employee has a preference for a shift they cannot
/// work, when a coverage minimum exceeds the number of employees able
/// to work that shift, or when the minimums summed across shifts exceed
/// the whole staff — all instance errors, not search states. These
/// checks are declaration sanity, not a satisfiability promise: an
/// instance can pass them and still be unsatisfiable once successions
/// and rest windows interact, in which case a run is best-effort within
/// its budget.
#[must_use]
pub fn schedule_problem(instance: &Instance) -> CspProblem<Shift, ScheduleQuality> {
    let days = instance.days;
    let staff = instance.employees.len();
    let total_minimum: u32 = instance.coverage_minimums.iter().sum();
    assert!(
        usize::try_from(total_minimum).is_ok_and(|need| need <= staff),
        "the coverage minimums summed across shifts must not exceed the staff"
    );
    let mut problem = CspProblem::new();

    // One batch per employee: the availability domain is per-employee.
    let mut columns: Vec<Vec<VariableId>> = Vec::new();
    for employee in &instance.employees {
        let mut domain = vec![Shift::Off];
        domain.extend(employee.can_work.iter().copied());
        for (day, wanted) in &employee.requests {
            assert!(
                *day < days && (*wanted == Shift::Off || employee.can_work.contains(wanted)),
                "a request must name a workable shift on a planned day"
            );
        }
        columns.push(problem.variables(days, domain));
    }

    // Coverage: one n-ary constraint per (day, working shift) over the
    // day's whole column.
    for day in 0..days {
        let day_index = usize::try_from(day).unwrap_or(usize::MAX);
        let scope: Vec<VariableId> = columns.iter().map(|column| column[day_index]).collect();
        for (index, shift) in WORKING_SHIFTS.iter().enumerate() {
            let minimum = instance.coverage_minimums[index];
            let able = instance
                .employees
                .iter()
                .filter(|employee| employee.can_work.contains(shift))
                .count();
            let need = usize::try_from(minimum).unwrap_or(usize::MAX);
            assert!(
                need <= able,
                "a coverage minimum must be satisfiable by the staff"
            );
            let wanted = *shift;
            problem.constraint(scope.clone(), move |values| {
                let staffed = values.iter().filter(|value| **value == wanted).count();
                staffed >= need
            });
        }
    }

    // Forbidden successions: pairwise, per employee, per day boundary.
    let day_count = usize::try_from(days).unwrap_or(usize::MAX);
    for column in &columns {
        for day in 1..day_count {
            let pairs = instance.forbidden_successions.clone();
            problem.constraint(vec![column[day - 1], column[day]], move |values| {
                !matches!(values, [today, tomorrow]
                    if pairs.iter().any(|(first, second)| first == today && second == tomorrow))
            });
        }
    }

    // Maximum consecutive working days: every window of max + 1 days
    // must contain at least one day off.
    let window = usize::try_from(instance.max_consecutive_workdays).unwrap_or(usize::MAX - 1) + 1;
    for column in &columns {
        for start in 0..column.len().saturating_sub(window - 1) {
            let scope = column[start..start + window].to_vec();
            problem.constraint(scope, |values| values.contains(&Shift::Off));
        }
    }

    // The declared objective, computed from the total assignment.
    let quality_instance = instance.clone();
    problem.soft_objective(move |state: &[Shift]| quality(&quality_instance, state))
}

/// The declared quality of a total assignment, computed directly from
/// the instance's rules (also the brute-force oracle's quality).
#[must_use]
pub fn quality(instance: &Instance, state: &[Shift]) -> ScheduleQuality {
    let mut worst_overshoot = 0_u32;
    for day in 0..instance.days {
        for (index, shift) in WORKING_SHIFTS.iter().enumerate() {
            let staffed = instance
                .employees
                .iter()
                .enumerate()
                .filter(|(employee, _)| state[instance.slot(*employee, day)] == *shift)
                .count();
            let staffed_count = u32::try_from(staffed).unwrap_or(u32::MAX);
            let overshoot = staffed_count.saturating_sub(instance.coverage_minimums[index]);
            worst_overshoot = worst_overshoot.max(overshoot);
        }
    }
    let mut preference_violations = 0_u32;
    for (employee, spec) in instance.employees.iter().enumerate() {
        for (day, wanted) in &spec.requests {
            if state[instance.slot(employee, *day)] != *wanted {
                preference_violations += 1;
            }
        }
    }
    ScheduleQuality {
        worst_overshoot,
        preference_violations,
    }
}

/// The pinned walkthrough instance: eight employees, two weeks, three
/// working shifts.
///
/// Availabilities and requests are a fixed table — big enough for
/// coverage, succession, and window constraints to interact, small
/// enough for the law suite to run in well under a second.
#[must_use]
pub fn two_week_instance() -> Instance {
    let all = || vec![Shift::Early, Shift::Late, Shift::Night];
    let no_nights = || vec![Shift::Early, Shift::Late];
    Instance {
        days: 14,
        employees: vec![
            Employee {
                name: "Ada",
                can_work: all(),
                requests: vec![(0, Shift::Early), (6, Shift::Off)],
            },
            Employee {
                name: "Bert",
                can_work: no_nights(),
                requests: vec![(3, Shift::Late)],
            },
            Employee {
                name: "Cy",
                can_work: all(),
                requests: vec![(6, Shift::Off), (13, Shift::Off)],
            },
            Employee {
                name: "Dana",
                can_work: all(),
                requests: vec![(1, Shift::Night)],
            },
            Employee {
                name: "Eve",
                can_work: no_nights(),
                requests: vec![(7, Shift::Early)],
            },
            Employee {
                name: "Femi",
                can_work: all(),
                requests: vec![(10, Shift::Off)],
            },
            Employee {
                name: "Gus",
                can_work: all(),
                requests: vec![(2, Shift::Late), (9, Shift::Off)],
            },
            Employee {
                name: "Hana",
                can_work: no_nights(),
                requests: vec![(12, Shift::Early)],
            },
        ],
        coverage_minimums: [2, 2, 1],
        max_consecutive_workdays: 5,
        forbidden_successions: vec![(Shift::Night, Shift::Early), (Shift::Night, Shift::Late)],
    }
}

/// The exhaustively enumerable oracle instance: two employees, three
/// days, two working shifts — 729 total assignments.
///
/// Chosen so every constraint family is live: Early coverage every day,
/// a forbidden succession, and a consecutive-workday window (three days
/// against a two-day maximum) that a fully-working employee violates.
#[must_use]
pub fn tiny_instance() -> Instance {
    Instance {
        days: 3,
        employees: vec![
            Employee {
                name: "Ada",
                can_work: vec![Shift::Early, Shift::Late],
                requests: vec![(0, Shift::Early)],
            },
            Employee {
                name: "Bert",
                can_work: vec![Shift::Early, Shift::Late],
                requests: vec![(2, Shift::Off)],
            },
        ],
        coverage_minimums: [1, 0, 0],
        max_consecutive_workdays: 2,
        forbidden_successions: vec![(Shift::Late, Shift::Early)],
    }
}

/// The comparison configuration shared by the runner and law harness.
pub const COMPARISON_DESTROY_SIZE: usize = 3;
/// The comparison budget in iterations.
pub const COMPARISON_BUDGET: u64 = 2_000;
/// The catch-up horizon: four comparison budgets.
pub const CATCH_UP_BUDGET: u64 = 4 * COMPARISON_BUDGET;
/// The late-acceptance history the comparison uses.
pub const COMPARISON_HISTORY: usize = 50;
/// The diversified variant's short history.
pub const DIVERSIFIED_HISTORY: usize = 5;

/// One comparison arm's terminal outcome.
///
/// The ranked half is the score itself — [`FeasibilityFirstScore`]
/// already orders feasibility first and then the declared quality in
/// field order, so no ranking is re-derived here — and the telemetry
/// half is evidence, deliberately outside the ordering.
///
/// [`FeasibilityFirstScore`]: constraint_solver_lns::FeasibilityFirstScore
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArmOutcome {
    /// The best score the arm reached — compare arms by this field.
    pub score: constraint_solver_lns::FeasibilityFirstScore<ScheduleQuality>,
    /// Accepted decisions that did not improve the current state.
    pub accepted_non_improving: u64,
    /// Decided iterations overall.
    pub decided: u64,
}

/// Runs one comparison arm on the two-week instance: shared seed
/// derivation, shared start, shared repair configuration — only the
/// acceptance policy and budget vary.
///
/// # Panics
///
/// Panics when `budget` is zero — a comparison arm with no work is a
/// harness error, not a measurement.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "harness configuration errors fail loudly at the call site"
)]
pub fn comparison_arm(
    seed: u64,
    policy: constraint_solver_lns::AcceptancePolicy,
    budget: u64,
) -> ArmOutcome {
    use constraint_solver_lns::{
        AcceptanceOutcome, DeterministicRng, Engine, Evaluation as _, IterationBudget,
        LifecycleEvent, NoPolicy, Observers, RecordingRecorder, ReproducibleRng as _, RunSequence,
        StoppingRule, TransactionOutcome,
    };
    let instance = two_week_instance();
    let problem = ScheduleProblem::new(instance);
    let root = DeterministicRng::new(seed);
    let mut init_rng = root.fork("initial-assignment");
    let initial = problem.random_assignment(&mut init_rng);
    let configuration = ComparisonConfiguration { seed, budget };
    let phase_budget = phase_work_budget(&problem, budget);
    let report = Engine::builder()
        .started(RunSequence::new().start_run(configuration))
        .problem(problem)
        .proposer(ScheduleProposer)
        .observers(Observers::new(NoPolicy, RecordingRecorder::default()))
        .initial(initial)
        .budget(IterationBudget::iterations(
            std::num::NonZeroU64::new(budget).expect("a comparison arm needs a nonzero budget"),
        ))
        .phase_work_budget(phase_budget)
        .rng(root.fork("search"))
        .stopping(StoppingRule::none())
        .acceptance(policy)
        .build()
        .run_to_terminal();
    let mut decided = 0;
    let mut accepted_non_improving = 0;
    for event in report.recorder().events() {
        let LifecycleEvent::Transaction(transaction) = event else {
            continue;
        };
        if let TransactionOutcome::Decided(decision) = &transaction.outcome {
            decided += 1;
            if decision.acceptance == AcceptanceOutcome::AcceptedNonImproving {
                accepted_non_improving += 1;
            }
        }
    }
    ArmOutcome {
        score: report.best.evaluation().score(),
        accepted_non_improving,
        decided,
    }
}

/// Readable configuration for one comparison arm.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ComparisonConfiguration {
    /// Deterministic seed.
    pub seed: u64,
    /// Charged-iteration budget.
    pub budget: u64,
}
