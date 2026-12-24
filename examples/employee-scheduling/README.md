# One week of employee assignments

Assign one of three people to each day. The score penalizes consecutive
assignments to the same person and deviations from each person's target
number of days. The example shows how to apply, score and undo one
assignment change.

## Run

From the workspace root:

```sh
cargo run --locked --release \
  -p constraint-solver-example-employee-scheduling
```

## Read the result

The JSON report lists score changes and the search trace. The fixture
proposes moves toward a built-in rotation. To model coverage,
availability and shift rules without supplying a target schedule, use
[Two-week shift scheduling](../lns-employee-scheduling/README.md).
