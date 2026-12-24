# Rectangle min-conflicts search

Give each of eight rectangles an integer position and require a
minimum gap. Conflicts come directly from the current geometry.
Candidate positions are derived from the other rectangles' edges.
This example shows how to use min-conflicts repair when a problem
already computes its own conflicts and has no static candidate menus.

## Run

From the workspace root:

```sh
cargo run --locked --release \
  -p constraint-solver-example-lns-rectangles-min-conflicts
```

## Read the result

For each of 20 seeds, the runner reports violations and distance from
a 16:9 aspect ratio. It writes the best layout to
`target/lns-rectangles-min-conflicts/best.svg`. Once a layout is
feasible, the conflict-only selector has no rectangles to free. The
aspect ratio therefore improves only while the solver repairs
conflicts, even if it still has iterations left.
