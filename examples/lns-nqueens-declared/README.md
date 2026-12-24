# Declared N-Queens with min-conflicts search

Declare one variable per column with the row numbers as its domain.
Each pair of columns has a constraint disallowing equal rows and
diagonal attacks. The same declaration lets you compare accepting
only improvements with accepting some sideways or worsening moves,
without changing the board rules.

## Run

From the workspace root:

```sh
cargo run --locked --release \
  -p constraint-solver-example-lns-nqueens-declared
```

## Read the result

The runner uses 100 seeds and a 2,000-iteration budget per seed on
16-by-16 boards. It compares greedy and late acceptance, then fixed
and reactive neighborhood sizes. Read the per-seed outcomes and
win/tie/loss counts before the summary. This is a repeatable policy
comparison within a fixed budget. No command-line flags change the
bundled board size or seed scan.
