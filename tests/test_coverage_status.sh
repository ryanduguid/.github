#!/usr/bin/env bash
# Exercise the status step without credentials or a GitHub connection. The
# reader CLI's omissions test supplies the missing-source failure upstream.
set -euo pipefail

workflow=.github/workflows/import-coverage.yml
job=$(sed -n '/^  preparation-status:$/,/^  [^ ]/p' "$workflow")
grep -Fq 'needs: prepare' <<<"$job"
grep -Fq '!cancelled() && needs.prepare.outputs.sha' <<<"$job"
grep -Fq "SHA: \${{ needs.prepare.outputs.sha }}" <<<"$job"
grep -Fq "RESULT: \${{ needs.prepare.result }}" <<<"$job"
grep -Fq 'statuses: write' <<<"$job"
step=$(sed -n '/^        run: |$/,$p' <<<"$job" | sed -n 's/^          //p')
test -n "$step"

gh() {
    printf '%s\n' "$@"
    return "${STUB_EXIT:-0}"
}
export -f gh
export GITHUB_SERVER_URL=https://github.com GITHUB_REPOSITORY=example/repo GITHUB_RUN_ID=17
export SHA=0123456789abcdef0123456789abcdef01234567
export GITHUB_SHA=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
for result in failure success; do
    args=$(RESULT="$result" bash -eo pipefail -c "$step")
    grep -Fxq "repos/example/repo/statuses/$SHA" <<<"$args"
    grep -Fxq "state=$result" <<<"$args"
    grep -Fxq 'context=Coverage preparation' <<<"$args"
    grep -Fxq 'target_url=https://github.com/example/repo/actions/runs/17' <<<"$args"
done
if RESULT=failure SHA=invalid bash -eo pipefail -c "$step"; then exit 1; fi
if RESULT=cancelled bash -eo pipefail -c "$step"; then exit 1; fi
if STUB_EXIT=1 RESULT=failure bash -eo pipefail -c "$step" >/dev/null; then exit 1; fi
