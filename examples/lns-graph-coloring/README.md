# Fixed-palette graph coloring

Given a graph and a fixed palette, choose one color for every vertex.
An edge is a conflict when both endpoints have the same color.
Keep the graph as an adjacency structure and compute conflicts from it,
or declare the same edge constraints in a generic model. Both choices
let the search propose changes from the full palette.

## Run

From the workspace root:

```sh
cargo test --locked \
  -p constraint-solver-example-lns-graph-coloring \
  --test equivalence_laws \
  both_entry_points_take_the_identical_trajectory
```

## Read the result

This library example has no binary. The integration test compares
search trajectories from both representations with identical seeds.
A coloring with zero violations respects every edge. A budgeted search
that stops with violations gives no lower bound on the number of
colors required.
