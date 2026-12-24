# Two-week shift scheduling

Assign every employee-day cell to an early, late or night shift, or
leave it off. Availability limits each cell's choices. The schedule
must meet minimum coverage, avoid forbidden shift successions, and
respect the limit on consecutive working days. Among equally feasible
schedules, improving the most overstaffed slot takes priority over
satisfying another shift preference.

The driver advances search in installments. An interactive application
could use each pause to show the best schedule and decide whether to
grant more work.

## Run

From the workspace root:

```sh
cargo run --locked --release \
  -p constraint-solver-example-lns-employee-scheduling
```

## Read the result

The runner prints progress at each pause, the best schedule found, the
observed and retained event counts, and a comparison of acceptance
policies on shared seeds and budgets. Zero violations indicate that
the schedule meets the declared constraints. Its score describes the
best schedule found for this built-in instance and budget.

To see how to declare a portfolio of repair operators and inspect
which operator the engine selected, run:

```sh
cargo run --locked --release \
  -p constraint-solver-example-lns-employee-scheduling \
  --bin portfolio_walkthrough
```
