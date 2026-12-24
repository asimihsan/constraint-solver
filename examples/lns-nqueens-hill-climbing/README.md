# N-Queens with first-choice hill climbing

Put one queen in each column of a 16-by-16 board, and choose its row.
A conflict is a pair sharing a row or a diagonal. Each iteration
proposes moving one random queen to another row, and greedy
acceptance keeps an improvement. This provides a simple baseline for
comparing larger search moves.

## Run

From the workspace root:

```sh
cargo run --locked --release \
  -p constraint-solver-example-lns-nqueens-hill-climbing
```

## Read the result

The runner scans up to 100 seeds with a budget of 2,000 iterations
each, stopping when it finds a conflict-free board. It prints the
terminal reason and best violation count for every seed tried.
Exhausting the budget leaves the result unresolved for that seed;
sampling moves does not certify a local optimum.
See [Permutation N-Queens](../lns-nqueens-permutation/README.md) next.
