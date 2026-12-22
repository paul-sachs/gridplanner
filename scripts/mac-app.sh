#!/usr/bin/env bash
# Builds GridPlanner and installs it as ~/Applications/GridPlanner.app, with its icon
# (assets/icon/GridPlanner.icns), through Rune's scripts/mac-app at the Rune rev pinned in
# Cargo.lock: it signs the bundle ad hoc, swaps it in atomically and opens it.
#
#   scripts/mac-app.sh [cargo build flags…]      (default: --release)
#
# e.g. `scripts/mac-app.sh --profile release-lean --no-default-features --features lean` for the
# small build.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
flags=("$@")
[ ${#flags[@]} -gt 0 ] || flags=(--release)

rune_manifest=$(cargo metadata --format-version 1 --manifest-path crates/app/Cargo.toml |
    python3 -c 'import json,sys; print(next(p["manifest_path"] for p in json.load(sys.stdin)["packages"] if p["name"] == "rune"))')
rune_src=$(cd "$(dirname "$rune_manifest")/../.." && pwd)

bin=$(cargo build -p gridplanner --bin gridplanner --message-format json-render-diagnostics "${flags[@]}" |
    python3 -c 'import json,sys
for line in sys.stdin:
    m = json.loads(line)
    if m.get("reason") == "compiler-artifact" and m["target"]["name"] == "gridplanner" and "bin" in m["target"]["kind"]:
        print(m["executable"])')
"$rune_src/scripts/mac-app" --name GridPlanner --id io.github.paul-sachs.gridplanner --exe gridplanner \
    --bin "$bin" --icon assets/icon/GridPlanner.icns
