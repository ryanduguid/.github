#!/usr/bin/env bash
# Measure the line coverage of .githooks/commit-msg under its tests and write
# coverage/commit-msg.lcov for Codecov. kcov reads the hook's shell lines and
# report.py checks and formats them, failing below 100%.
#
#     KCOV=/path/to/kcov PYTHON=/path/to/python bash tests/coverage/measure.sh
#
# kcov runs the hook under bash.
set -euo pipefail

repo=$(cd "$(dirname "$0")/../.." && pwd)
out=$repo/coverage
rm -rf "$out"
mkdir -p "$out"

export HOOK_COVERAGE_REPO=$repo HOOK_COVERAGE_DIR=$out
HOOK_COVERAGE_KCOV=$(command -v "${KCOV:-kcov}")
HOOK_COVERAGE_PYTHON=$(command -v "${PYTHON:-python3}")
export HOOK_COVERAGE_KCOV

status=0
for test in "$repo"/tests/test_commit_msg_hook*.sh; do
	bash "$test" "$repo/tests/coverage/hook" || status=1
done

"$HOOK_COVERAGE_PYTHON" -I "$repo/tests/coverage/report.py" "$repo/.githooks/commit-msg" "$out" || status=1
exit "$status"
