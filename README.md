# Constraint Solver

Finite-search is a Rust library for visiting finite combinations in a defined order.
Use it to enumerate assignments, skip prefixes that cannot work, or stop at a work limit.

## Visit two choices for each of two items

Give the visitor a size for each axis. For `[2, 2]`, both axes have choices
`0` and `1`. The visitor borrows each tuple and the last axis varies
fastest. This example copies the tuples so it can check the complete result.

```rust
use constraint_solver_finite_search::{VisitOutcome, visit_assignments};
use std::{convert::Infallible, ops::ControlFlow};

let mut tuples = Vec::new();
let report = visit_assignments(&[2, 2], None, |tuple, _changed_axis| {
    tuples.push(tuple.to_vec());
    Ok::<_, Infallible>(ControlFlow::<()>::Continue(()))
})
.unwrap();

assert_eq!(report.outcome, VisitOutcome::Exhausted);
assert_eq!(
    tuples,
    [vec![0, 0], vec![0, 1], vec![1, 0], vec![1, 1]],
);
```

An axis of size zero yields no tuples. With no axes, there is one empty
tuple. The crate also provides prefix pruning, operations on bounded
directed acyclic graphs, and lexicographic selection.

## Run the tests

From the workspace root, use Cargo and rustup. The workspace pins Rust
1.100.1 in `rust-toolchain.toml`.

```sh
cargo test --locked -p constraint-solver-finite-search
```

## Verify the proofs

The locked Verus profile targets ARM64 Linux and macOS. Install Bash,
Mise, rustup, and Python 3.11 or later. The proof script uses the
workspace's Rust toolchain to compile the controls and installs the
separate Rust version pinned for Verus if needed.

```sh
bash scripts/check-finite-search-verus
```

The script verifies the traversal proofs and checks that intentional
changes to the traversal code fail verification.

## License

The source uses MPL-2.0. See [LICENSE](LICENSE) and the file headers.
