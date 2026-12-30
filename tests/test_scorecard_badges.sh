#!/usr/bin/env bash
# Run the badge step of .github/workflows/scorecard-badges.yml against stub
# curl and git commands, to check how it treats a repository with no score.
set -u

ROOT=$(cd "$(dirname "$0")/.." && pwd)
WORK=$(mktemp -d) || {
	printf 'failed to create temporary directory\n' >&2
	exit 1
}
[ -n "$WORK" ] || exit 1
trap 'cd /; [ -n "${WORK:-}" ] && rm -rf "$WORK"' EXIT
mkdir "$WORK/bin"

# The step is the last `run: |` block, indented by 10 spaces.
sed -n '/^        run: |$/,$p' "$ROOT/.github/workflows/scorecard-badges.yml" |
	sed '1d; s/^          //' >"$WORK/step.sh"

# curl writes a scored badge, unless the repository is listed in $NOSCORE
# (a badge with no score) or $UNREACHABLE (a failed request).
cat >"$WORK/bin/curl" <<'EOF'
#!/usr/bin/env bash
while [ $# -gt 0 ]; do
	case $1 in -o) out=$2 ;; https://*) url=$1 ;; esac
	shift
done
repo=${url#*github.com/}
case " $UNREACHABLE " in *" ${repo%%\?*} "*) exit 22 ;; esac
for r in $NOSCORE; do
	case $url in *"/$r?"*) echo '<title>Scorecard: invalid</title>' >"$out"; exit 0 ;; esac
done
echo '<title>Scorecard: 7.5</title>' >"$out"
EOF
# git: the badges branch is absent; a push is recorded in push.log.
cat >"$WORK/bin/git" <<'EOF'
#!/usr/bin/env bash
for a in "$@"; do
	case $a in
	init) mkdir -p badges ;;
	fetch) exit 1 ;;
	ls-remote) exit 2 ;;
	rev-parse) exit 1 ;;
	push) echo pushed >>"$LOG" ;;
	esac
done
exit 0
EOF
chmod +x "$WORK/bin/curl" "$WORK/bin/git"

pass=0
fail=0

# check <label> <expected exit> <expected output pattern> <pushed: 0|1>
# with NOSCORE and UNREACHABLE set by the caller.
check() {
	rm -rf "${WORK:?}/run"
	mkdir "$WORK/run"
	: >"$WORK/push.log"
	(cd "$WORK/run" && PATH="$WORK/bin:$PATH" LOG="$WORK/push.log" TOKEN=x \
		bash -e "$WORK/step.sh" >out.txt 2>&1)
	code=$?
	pushed=$(grep -c pushed "$WORK/push.log")
	if [ "$code" -eq "$2" ] && { [ -z "$3" ] || grep -q -- "$3" "$WORK/run/out.txt"; } &&
		[ "$pushed" -eq "$4" ]; then
		pass=$((pass + 1))
		printf 'ok   %s\n' "$1"
	else
		fail=$((fail + 1))
		printf 'FAIL %s (exit %s, pushed %s)\n' "$1" "$code" "$pushed"
		cat "$WORK/run/out.txt"
	fi
}

NOSCORE="" UNREACHABLE="" check "every repository scored" 0 '' 1
export NOSCORE="ryanduguid/MonthEndgame" UNREACHABLE=""
check "one repository unscored: warns, still publishes" 0 \
	'::warning::No Scorecard score for ryanduguid/MonthEndgame' 1
export NOSCORE="" UNREACHABLE="ryanduguid/Ozzit"
check "one request fails: errors, still publishes" 1 \
	'::error::Could not fetch the badge for ryanduguid/Ozzit' 1
export NOSCORE="DiogenesLamp HadesHelm Alcuin ApollinaireASCII BigSister Laconic PlutarchPages reformed-agent Graft .github DrDebits OzFPA Ozzit PaulGoodman MonthEndgame aasb-corpus au-accounting-hotkeys australian-accounting australian-accounting-skills homebrew-tap release-policy ryanduguid.github.io"
export UNREACHABLE=""
check "no repository scored: fails" 1 '::error::No repository has a Scorecard score' 1

printf '%s passed, %s failed\n' "$pass" "$fail"
[ "$fail" -eq 0 ]
