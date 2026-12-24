# Four queens with reversible moves

Place one queen in each column of a four-by-four board. Choose the
queen's row in each column and count pairs that share a row or
diagonal. Each reversible move changes one column, illustrating how
the application can score and undo a small change without replacing
the whole board.

## Run

From the workspace root:

```sh
cargo run --locked --release \
  -p constraint-solver-example-nqueens
```

## Read the result

The JSON trace shows a drop from a conflicting board to a final score of
zero attacking pairs. The move generator proposes a known target
placement for this fixture. For a model that declares the constraints
and lets the search choose the placement, see
[Declared N-Queens](../lns-nqueens-declared/README.md).
