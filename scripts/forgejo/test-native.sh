#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
set -euo pipefail
unset GITHUB_TOKEN FORGEJO_TOKEN GITEA_TOKEN CARGO_GIT_READ_TOKEN
export CARGO_NET_OFFLINE=true

scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
nextest="$(mise x cargo:cargo-nextest@0.9.154 -- which cargo-nextest)"
export PATH="${nextest%/*}:$PATH"
cargo fmt -p constraint-solver-core -- --check
cargo clippy --locked -p constraint-solver-core --lib --all-features -- -D warnings
cargo nextest --version
cargo nextest run --locked --workspace --all-features --cargo-profile test-release --no-fail-fast
cargo test --locked --workspace --all-features --profile test-release --doc
git diff --exit-code HEAD -- Cargo.lock

package=constraint-solver-example-lns-selector-study
cargo run --locked --profile test-release -p "$package" \
  --bin "$package" -- "$scratch/study"
python3 -I - "$scratch/study/artifact-manifest.json" <<'PYTHON'
import json
from pathlib import Path
import sys

evidence = json.loads(Path(sys.argv[1]).read_bytes())
study_rows = evidence["study_rows"]
replay_rows = evidence["replay_rows"]
print(f"Selector production rows: {study_rows}; replay rows: {replay_rows}")
if (study_rows, replay_rows) != (1300, 26):
    raise SystemExit("Selector production and replay counts differ from the pinned matrix")
PYTHON
cargo test --locked --profile test-release -p "$package" --bin "$package" \
  tests::production_bundle_rejects_a_row_copied_from_another_seed -- --exact --ignored \
  | tee "$scratch/selector-rejection.log"
grep -Fq 'test tests::production_bundle_rejects_a_row_copied_from_another_seed ... ok' \
  "$scratch/selector-rejection.log"
(cd "$scratch/study" && sha256sum -- artifact-manifest.json raw-results.jsonl replay-slice.jsonl report.md)
git diff --exit-code HEAD -- Cargo.lock
