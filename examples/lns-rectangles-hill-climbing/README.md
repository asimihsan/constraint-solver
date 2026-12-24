# Rectangle layout with hill climbing

Choose a grid position for each rectangle and maintain a minimum gap.
Prefer shorter distances between connected rectangles, then prefer a
bounding box closer to the target aspect ratio if distances tie.
Moving one rectangle at a time shows why a collision-free placement
can still leave room for improvement.

## Run

From the workspace root:

```sh
cargo run --locked --release \
  -p constraint-solver-example-lns-rectangles-hill-climbing
```

## Read the result

The runner prints the violation count, connection distance and aspect
deviation for each of 20 seeds, with up to 4,000 iterations per seed.
Compare violation counts first, then the two quality values in order.
The best placement found is a budgeted result, not a global optimum.
[Rectangle destroy and repair](../lns-rectangles-destroy-repair/README.md)
frees two random rectangles and places them near their partners.
