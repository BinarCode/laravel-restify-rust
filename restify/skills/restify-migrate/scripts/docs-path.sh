#!/usr/bin/env sh
# Prints the directory of the Restify guides for the version a Rust application depends on.
# Run it in the Rust application, or give that application's folder: docs-path.sh ../my-api
set -eu

app=${1:-.}

if [ ! -f "$app/Cargo.toml" ]; then
    echo "No Cargo.toml in the folder '$app'. Run this in the Rust application, or give its folder: $0 ../my-api" >&2
    exit 1
fi

host=$(rustc -vV | awk '/^host:/ { print $2 }')

meta=$(cargo metadata --format-version 1 --offline --manifest-path "$app/Cargo.toml" --filter-platform "$host" 2>/dev/null || cargo metadata --format-version 1 --manifest-path "$app/Cargo.toml" --filter-platform "$host")

printf '%s' "$meta" | python3 -c '
import json, os, sys
meta = json.load(sys.stdin)
for pkg in meta["packages"]:
    if pkg["name"] == "laravel-restify":
        print(os.path.join(os.path.dirname(pkg["manifest_path"]), "docs"))
        sys.exit(0)
sys.exit("laravel-restify package not found in cargo metadata: add it to the Rust application'"'"'s Cargo.toml")
'
