# Rectangle layout with destroy and repair

Place rectangles on a grid with a minimum gap, and put connected
rectangles close together before optimizing bounding-box aspect ratio.
Rather than move one rectangle at a time, free two and place them
near the rectangles they connect to. On a tight grid a freed
rectangle may run out of conflict-free slots, making repair failure
part of the example.

## Run

From the workspace root:

```sh
cargo run --locked --release \
  -p constraint-solver-example-lns-rectangles-destroy-repair
```

## Read the result

The first comparison gives hill climbing and repair the same
4,000-iteration budget per seed across 20 seeds. Compare violations,
then connection distance and aspect deviation. The tight-strip
comparison records what happens when repair fails: a passed
iteration versus a charged no-op. The iteration budget controls the
comparison without equating the work done by each operator.
