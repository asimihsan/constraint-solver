# Constraint Solver

Constraint Solver is a set of Rust libraries for exploring finite choices
under explicit constraints. Use exhaustive search to cover a small problem,
or improve a candidate within a fixed search budget.

## Why use it?

Suppose two people can each cover either of two shifts, but neither can work
both shifts. There are four assignments and only two satisfy the rule. Larger
schedules quickly outgrow manual enumeration. A solver keeps the problem's
choices and rules explicit so you can change one assumption and compare the
result.

## Quick start

Clone this repository and install [Rustup](https://rustup.rs/). Start
with the test for ordered finite traversal in the checkout.

```sh
cargo test --locked -p constraint-solver-finite-search \
  --test traversal visits_ordered_tuples
```

One test should pass. It visits all six assignments in a two-by-three
domain in a stable order.

## Model the two shifts

Give the visitor two choices for each shift. Person 0 is Ada and person 1
is Bert. Each visit supplies one candidate schedule as a borrowed slice.
Keep the schedules that assign different people to morning and evening.

```rust
//! A finite traversal of two shifts and two people.
use constraint_solver_finite_search::{
    VisitOutcome, visit_assignments,
};
use std::{convert::Infallible, ops::ControlFlow};

fn main() -> Result<(), Infallible> {
    let choices_per_shift = [2, 2];
    let mut valid_schedules = Vec::new();

    // Visit every morning/evening assignment without a visit limit.
    let report = visit_assignments(
        &choices_per_shift,
        None,
        |schedule, _first_changed| {
            let morning = schedule[0];
            let evening = schedule[1];

            // A valid schedule gives each person at most one shift.
            if morning != evening {
                valid_schedules.push([morning, evening]);
            }

            Ok::<_, Infallible>(ControlFlow::<()>::Continue(()))
        },
    )?;

    assert_eq!(report.outcome, VisitOutcome::Exhausted);
    assert_eq!(report.visited, 4);
    assert_eq!(valid_schedules, [[0, 1], [1, 0]]);
    Ok(())
}
```

Save the example as `crates/finite-search/examples/shifts.rs` and run it
from the checkout. The assertions verify both valid schedules.

```sh
cargo run --locked -p constraint-solver-finite-search --example shifts
```

The visitor enumerates the domain. The closure decides which assignments
meet the rule. Exhaustion covers the entire domain, while a budget cutoff
can leave assignments unchecked. Budgeted local search can improve a
candidate without establishing that it is optimal.

## Explore larger models

Each example has its own run instructions and explains its output.

- **Scheduling:** Start with [one week of employee assignments](examples/employee-scheduling/README.md)
  to see a reversible move. Continue to [two-week shift scheduling](examples/lns-employee-scheduling/README.md)
  for coverage, preferences and repairs.
- **Board problems:** Try [four queens](examples/nqueens/README.md),
  then compare [first-choice hill climbing](examples/lns-nqueens-hill-climbing/README.md),
  [permutation repair](examples/lns-nqueens-permutation/README.md), and
  [declared N-Queens](examples/lns-nqueens-declared/README.md).
  [Graph coloring](examples/lns-graph-coloring/README.md) shows two ways
  to express the same constraints.
- **Layout:** Compare [hill climbing](examples/lns-rectangles-hill-climbing/README.md),
  [destroy and repair](examples/lns-rectangles-destroy-repair/README.md),
  and [min-conflicts search](examples/lns-rectangles-min-conflicts/README.md)
  for rectangle placement. [Synthetic diagram routing](examples/diagram-synthetic/README.md)
  compares route assignments with exact and local search.
- **Search experiments:** Use the [one-dimensional search fixture](examples/ackley/README.md)
  to inspect a short trace or the [selector study](examples/lns-selector-study/README.md)
  to compare how five ways of choosing variables for repair affect the
  results.

## Choose a search approach

### Enumerate a small problem

Start with [Finite Search](crates/finite-search) when you can afford to
check every assignment or can safely prune whole groups of candidates.
The two-shift example has only four assignments. An exhausted traversal
covers the search space you supplied, including any groups your pruning
rule can rule out. A cutoff leaves some candidates unchecked.

### Model constraints and score moves

When the rules or score grow beyond one predicate, use
[Model](crates/model) for domain variables, constraints and scores, and
[Core](crates/core) to run search. The
[diagram routing fixture](examples/diagram-synthetic/README.md) shows a
bounded exact solver checking lanes and a local search applying and
undoing lane changes. An exact solver can establish feasibility or
optimality when it completes the relevant search. Reversible moves are an
implementation technique and carry no such guarantee on their own.

### Repair part of a candidate

Use [Large-neighborhood search](crates/lns) when you have a candidate
schedule or layout and can investigate changes to a subset of it within a
budget. In [two-week scheduling](examples/lns-employee-scheduling/README.md),
changing several related shifts can improve coverage or preferences while
keeping the rest of the schedule. Track the best result and its stop
reason. Running out of work budget leaves optimality unresolved.

### Compare propagation backends

When finite-domain constraints can rule out many candidate values before
assignment, compare the [Pumpkin backend](crates/pumpkin-backend) and the
[conflict-graph backend](crates/conflict-graph-backend) on your model. For
example, mutually exclusive route lanes let a solver discard a lane
from another route's choices as soon as it is assigned. Check that the
backend supports the constraints you need, and compare solve status and
work under the same budget. The solver's terminal status determines
whether the result carries a proof or reflects the search completed so far.

## Tests

The workspace uses Cargo Nextest 0.9.152 to isolate tests that count process-wide allocations.

```sh
cargo install --locked cargo-nextest --version 0.9.152
cargo nextest run --locked --workspace --all-features \
  --cargo-profile test-release
cargo test --locked --workspace --all-features \
  --profile test-release --doc
```

For the finite-search proofs and negative controls, install Mise, rustup,
and Python 3.11 or newer, then run
`bash scripts/check-finite-search-verus`. The locked Verus profile supports
Linux and macOS ARM64.

## License

[Mozilla Public License 2.0](LICENSE). See the file headers for attribution. The upstream Pumpkin components use MIT or Apache-2.0.
