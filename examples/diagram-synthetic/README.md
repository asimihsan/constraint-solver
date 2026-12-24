# Route selection for a synthetic diagram

Choose lanes for routes between fixed boxes in a small diagram.
Two routes on the same lane count as a conflict, and the objective also
penalizes distance from preferred lanes. The fixture puts the same
layout into several search paths so you can
inspect how each represents candidates and checks the chosen assignment.

## Run

From the workspace root:

```sh
cargo run --locked --release \
  -p constraint-solver-example-diagram-synthetic
```

## Read the result

The output is a JSON report. Start with `local_search`, `exact_solve`,
and `candidate_selection`; the latter two have corresponding
assignment checks and applied scores. Other fields cover layout
choices and repair. The input is built in and the exact search has a
fixed budget. This runner reports decisions and scores for the
fixture; it does not render a diagram or take a user-supplied graph.
