#!/bin/sh
# Runs the finished program from the outside. Usage: scripts/test-cli.sh PROGRAM
set -eu
bin=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export XDG_DATA_HOME="$work/data" XDG_CONFIG_HOME="$work/config" XDG_CACHE_HOME="$work/cache"

fail() { echo "FAILED: $1" >&2; exit 1; }

"$bin" --help | grep -q "Usage: tlig-benchmark" || fail "--help"
"$bin" --version | grep -Eq '^tlig-benchmark [0-9]+\.[0-9]+\.[0-9]+$' || fail "--version"

# A reader that stops early is fine.
for option in --help --json; do
    { "$bin" "$option" 2>"$work/err" || true; } | true
    [ ! -s "$work/err" ] || fail "$option with nobody reading: $(cat "$work/err")"
done

refused() {
    want=$1
    shift
    if "$bin" "$@" >/dev/null 2>"$work/err"; then fail "$* was accepted"; fi
    grep -q -- "$want" "$work/err" || fail "$*: $(cat "$work/err")"
}
refused "unknown option --nope" --nope
refused "needs a number of seconds" --record
refused "needs a number of seconds" --record 0
refused "unknown benchmark part x" --bench x
refused "no page called zzz" --page zzz

"$bin" --json | grep -q '"generation"' || fail "--json"
file=$("$bin" --record 1.5)
[ -s "$file" ] || fail "--record"
gzip -dc "$file" | head -n 1 | grep -q '"format":"tlig-trace"' || fail "the recording's header"
"$bin" --bench memory --folder "$work" | grep -q "Latency (random access)" || fail "--bench"
echo "command line: all good"
