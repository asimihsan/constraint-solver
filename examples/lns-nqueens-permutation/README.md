# N-Queens with permutation repair

Place one queen in each column and use each row once. Represent the
rows as a permutation so row conflicts cannot occur. Free four
columns, then assign those columns a new permutation of their
previous rows. The repair preserves the row constraint while letting
search address diagonal conflicts with multi-queen moves.

## Run

From the workspace root:

```sh
cargo run --locked --release \
  -p constraint-solver-example-lns-nqueens-permutation
```

## Read the result

The runner compares the repair with first-choice hill climbing on the
same 100 seeds and 2,000-iteration budgets for a 16-by-16 board. Look
for seed-by-seed outcomes, solve counts and an example board. The
iteration budgets match, but an iteration can rearrange several
queens here; the comparison does not normalize for computational cost.
