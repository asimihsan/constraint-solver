# One-dimensional reversible search

Start at an integer position of 4 and minimize its square. The move
generator offers the current position and a step toward zero. This
exposes how a small problem plugs into the reversible-search API:
propose a move, apply it, evaluate the resulting score, and undo
changes as needed.

## Run

From the workspace root:

```sh
cargo run --locked --release \
  -p constraint-solver-example-ackley
```

## Read the result

The JSON report records the initial score of 16, the final score of
zero, the stop reason, and the move trace. This is a deterministic
proof fixture with a built-in target and move policy. It does not
implement the full Ackley function or accept a user-supplied objective.
See [N-Queens](../nqueens/README.md) for a multi-variable fixture.
