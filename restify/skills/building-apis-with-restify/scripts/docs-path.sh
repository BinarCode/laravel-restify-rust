#!/usr/bin/env sh
# Prints the directory of the Restify guides for the version this application depends on.
set -eu

host=$(rustc -vV | awk '/^host:/ { print $2 }')

meta=$(cargo metadata --format-version 1 --offline --filter-platform "$host" 2>/dev/null || cargo metadata --format-version 1 --filter-platform "$host")

printf '%s' "$meta" | python3 -c '
import json, os, sys
meta = json.load(sys.stdin)
for pkg in meta["packages"]:
    if pkg["name"] == "laravel-restify":
        print(os.path.join(os.path.dirname(pkg["manifest_path"]), "docs"))
        sys.exit(0)
sys.exit("laravel-restify package not found in cargo metadata")
'
