#!/usr/bin/env bash
# Keep only the inputs that each fuzz target needs for what it has reached. Long runs leave
# many that are nearly the same, and then `tsr fuzz` does not see here what it sees in CI.
#
#   scripts/fuzz-trim.sh [target...]   (default: all of them)
set -euo pipefail

host="$(rustc +nightly -vV | sed -n 's/^host: //p')"
cd "$(dirname "$0")/../fuzz"
[ $# -gt 0 ] || set -- $(sed -n 's/^name = "\([a-z_]*\)"$/\1/p' Cargo.toml)
cargo +nightly fuzz build --target "$host"

pids=()
for name in "$@"; do
    mkdir -p "corpus/$name"
    before="$(ls "corpus/$name" | wc -l)"
    (
        cargo +nightly fuzz cmin --target "$host" "$name" "corpus/$name" >"corpus/$name.log" 2>&1 ||
            { echo "✗ $name" >&2; tail -20 "corpus/$name.log" >&2; exit 1; }
        echo "✓ $name: $before inputs, now $(ls "corpus/$name" | wc -l)"
    ) &
    pids+=($!)
done

status=0
for pid in "${pids[@]}"; do
    wait "$pid" || status=1
done
exit "$status"
