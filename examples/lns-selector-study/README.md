# Matched destroy-set selector study

Compare five ways to choose which variables to free before a repair.
The variables represent rectangle positions, vertex colors, queen
rows or employee shifts, depending on the fixture. The arms share
starting states and budgets. The comparison measures each selector
together with its repair procedure.

The [checked-in protocol](benchmarks/destroy-set-selector-study-v1.toml)
provides the seed lists, fixture families, budgets and scoring rules.

## Run

From the workspace root:

```sh
study=constraint-solver-example-lns-selector-study
cargo run --locked --profile test-release -p "$study" --bin "$study" \
  -- manifest
```

## Read the result

The manifest command prints the fixture inventory without running the
study. The main binary requires the `test-release` profile even for
this command.

To generate the full artifact bundle, choose an output directory that
does not exist. This is a longer run with 1,300 study rows and 26
deterministic replay rows.

```sh
study=constraint-solver-example-lns-selector-study
cargo run --locked --profile test-release -p "$study" --bin "$study" \
  -- selector-study-output
```

Start with `report.md` for per-arm comparisons and `raw-results.jsonl`
for individual runs. The bundle also includes the protocol, fixture
manifest, aggregates and replay data. Timings are diagnostic;
comparisons are within the frozen fixtures and budgets.

Revalidate a retained bundle and render its report to a new file:

```sh
study=constraint-solver-example-lns-selector-study
cargo run --locked --profile test-release -p "$study" --bin "$study" \
  -- render-report selector-study-output selector-study-report.md
```
