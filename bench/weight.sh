#!/usr/bin/env bash
# Measures what each combination of the crate's features costs the example app: the crates in its
# dependency tree, a clean release build's time, and the release binary's size, stripped and not.
#
#   bench/weight.sh [label]
#
# Writes `bench/results/<label>/weight.md`. Each build starts from an empty target folder, so it
# compiles every dependency, as a first build or a CI build without a cache does. The downloaded
# sources are shared, so no build downloads anything. Settings: JOBS (4), RESTIFY_TARGET_VOLUME.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
LABEL="${1:-current}"
JOBS="${JOBS:-4}"
VOLUME="${RESTIFY_TARGET_VOLUME:-restify-rust-target-bench}"
OUT="$ROOT/bench/results/$LABEL"
mkdir -p "$OUT"

COMBINATIONS=(
    "default|"
    "none|--no-default-features"
    "mcp|--no-default-features --features mcp"
    "openapi|--no-default-features --features openapi"
)

{
    echo "| Features | Crates | Clean release build | Binary | Stripped |"
    echo "| --- | --- | --- | --- | --- |"
} >"$OUT/weight.md"

for combination in "${COMBINATIONS[@]}"; do
    IFS='|' read -r name flags <<<"$combination"
    echo "==> $name: $flags"
    # shellcheck disable=SC2086 # the flags are separate words
    line="$(docker run --rm -v "$ROOT":/work -w /work -v restify-rust-cargo:/usr/local/cargo/registry \
        -v "$VOLUME":/target -e CARGO_TERM_COLOR=never rust:1.99-bookworm sh -c "
        set -e
        export CARGO_TARGET_DIR=/target/weight
        crates=\$(cargo tree -p restify-example -e normal --prefix none $flags | sort -u | wc -l)
        rm -rf /target/weight
        start=\$(date +%s)
        cargo build --release -p restify-example -j $JOBS $flags >/dev/null 2>&1
        seconds=\$((\$(date +%s) - start))
        binary=/target/weight/release/restify-example
        strip -o /tmp/stripped \$binary
        size=\$(stat -c %s \$binary)
        stripped=\$(stat -c %s /tmp/stripped)
        rm -rf /target/weight
        echo \"$name|\$crates|\$seconds|\$size|\$stripped\"
    ")"
    IFS='|' read -r _ crates seconds size stripped <<<"$line"
    printf '| %s | %s | %s s | %.2f MiB (%s bytes) | %.2f MiB (%s bytes) |\n' "$name" "$crates" "$seconds" \
        "$(echo "$size / 1048576" | bc -l)" "$size" "$(echo "$stripped / 1048576" | bc -l)" "$stripped" \
        | tee -a "$OUT/weight.md"
done
