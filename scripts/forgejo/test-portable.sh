#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
set -euo pipefail
unset GITHUB_TOKEN FORGEJO_TOKEN GITEA_TOKEN CARGO_GIT_READ_TOKEN
export CARGO_NET_OFFLINE=true

scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
package=constraint-solver-pumpkin-backend
node="$(mise x node@26.14.0 -- which node)"
export PATH="${node%/*}:$PATH"
node --version
wasm_runner="$(mise where github:wasm-bindgen/wasm-bindgen@0.2.130)/wasm-bindgen-test-runner"
test -x "$wasm_runner"
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER="$wasm_runner"

run_wasm() {
  local test_target="$1" test_case="$2"
  local log="$scratch/$test_case.log"
  cargo test --locked --profile test-release --target wasm32-unknown-unknown \
    -p "$package" --test "$test_target" "$test_case" -- --exact 2>&1 | tee "$log"
  grep -Fq 'test result: ok. 1 passed' "$log"
}
run_wasm wasm_candidate_selection pumpkin_candidate_selection_solves_tiny_problem_under_wasm
run_wasm wasm_candidate_selection pumpkin_candidate_selection_pool_solves_under_wasm
run_wasm wasm_candidate_selection pumpkin_candidate_selection_canonical_ties_match_public_id_order_under_wasm
run_wasm wasm_exact_capability_audit pumpkin_exact_capability_audit_runs_under_wasm
cargo test --locked --profile test-release --target wasm32-unknown-unknown \
  -p constraint-solver-conflict-graph-backend --test platform_projection \
  2>&1 | tee "$scratch/platform.log"
grep -Fq 'test result: ok. 4 passed' "$scratch/platform.log"
git diff --exit-code HEAD -- Cargo.lock

export GECKODRIVER="$(command -v geckodriver)"
unset CHROMEDRIVER
firefox_root="${PLAYWRIGHT_BROWSERS_PATH:-/ms-playwright}"
firefox="$firefox_root/firefox-${FORGEJO_FIREFOX_REVISION:?missing baked Firefox revision}/firefox/firefox"
test -x "$firefox"
"$firefox" --version
"$GECKODRIVER" --version
export WASM_BINDGEN_TEST_WEBDRIVER_JSON="$scratch/firefox-webdriver.json"
export WASM_BINDGEN_TEST_ONLY_WEB=1 WASM_BINDGEN_TEST_TIMEOUT=180
python3 - "$firefox" "$WASM_BINDGEN_TEST_WEBDRIVER_JSON" <<'PYTHON'
import json
from pathlib import Path
import sys

Path(sys.argv[2]).write_text(
    json.dumps({"moz:firefoxOptions": {"binary": sys.argv[1], "args": ["-headless"]}}),
    encoding="utf-8",
)
PYTHON

run_firefox() {
  local test_case="$1"
  local log="$scratch/$test_case.log"
  cargo test --locked --profile test-release --target wasm32-unknown-unknown \
    -p constraint-solver-pumpkin-backend --test domain_proof_wasm \
    "$test_case" -- --exact --nocapture 2>&1 | tee "$log"
  grep -Fq 'test result: ok. 1 passed' "$log"
}
run_firefox browser_executes_shared_real_api_fixture_and_matches_native_bytes
run_firefox browser_decodes_and_resumes_native_authenticated_checkpoint
git diff --exit-code HEAD -- Cargo.lock
