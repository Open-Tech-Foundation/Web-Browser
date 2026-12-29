#!/usr/bin/env bash
# Run every fuzz target briefly, all at the same time: a regression gate, not a
# discovery campaign. Any crash fails it, and so does a target if under
# 20% of its inputs got as far as what it tests; each says at its top what counts. Needs
# cargo-fuzz and a nightly toolchain.
#
#   scripts/fuzz.sh [seconds] [target...]   (default: 30, all of them)
#
# `--target` is the nightly toolchain's host, passed explicitly: cargo-fuzz
# otherwise defaults to the triple it was itself built for, and a prebuilt
# cargo-fuzz (as CI installs) is static musl, for which no std is installed.
set -euo pipefail

seconds="${1:-30}"
shift || true
# libFuzzer takes anything else as no limit.
[[ "$seconds" =~ ^[1-9][0-9]*$ ]] || { echo "not a number of seconds: $seconds" >&2; exit 2; }
host="$(rustc +nightly -vV | sed -n 's/^host: //p')"
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
cd fuzz
[ $# -gt 0 ] || set -- $(sed -n 's/^name = "\([a-z_]*\)"$/\1/p' Cargo.toml)
cargo +nightly fuzz build --target "$host"

pids=()
for name in "$@"; do
    mkdir -p "corpus/$name"
    seeds=()
    [ ! -d "seeds/$name" ] || seeds=("seeds/$name")
    words=()
    [ ! -f "dicts/$name.dict" ] || words=("-dict=dicts/$name.dict")
    cargo +nightly fuzz run --target "$host" "$name" "corpus/$name" "${seeds[@]}" -- "${words[@]}" \
        -max_total_time="$seconds" -rss_limit_mb=1024 -timeout=10 -max_len=8192 \
        >"corpus/$name.log" 2>&1 &
    pids+=($!)
done

status=0
for name in "$@"; do
    if wait "${pids[0]}"; then
        reach="$(sed -n 's/^reach: //p' "corpus/$name.log" | tail -1)"
        percent="${reach##*, }"
        mark="✓"
        if [ -z "$reach" ] || [ "${percent%\%}" -lt 20 ]; then
            mark="✗ under 20% reached what it tests:"
            status=1
        fi
        echo "$mark $name: $(grep -E '^Done' "corpus/$name.log" | tail -1); reach ${reach:-unknown}"
    else
        echo "✗ $name" >&2
        tail -40 "corpus/$name.log" >&2
        status=1
    fi
    pids=("${pids[@]:1}")
done
exit "$status"
