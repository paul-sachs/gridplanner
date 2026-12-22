#!/usr/bin/env bash
# Builds the web version of GridPlanner into a static folder (default target/web) with Rune's
# web-build.sh at the Rune rev pinned in Cargo.lock: the lean `web` feature set, the size
# preset, and our own page (crates/app/web/index.html, with the "needs WebGPU" notice).
#
#   scripts/web-build.sh [--out DIR] [--dev] [--wasm-opt] [extra web-build.sh flags…]
#
# --dev        fast unoptimized build (about 5 s after an app edit, 2x the wasm size); for trying things.
# --wasm-opt   also try binaryen's wasm-opt -Oz (needs it on PATH). Off by default: it takes 70-100 s
#              on CI and Rune keeps its output only when it shrinks the brotli size, which for this
#              app it hasn't in any CI run (it grows it by about 3%), so it only costs time.
#
# Needs the wasm32-unknown-unknown target (rust-toolchain.toml adds it), wasm-bindgen-cli at the
# version in Cargo.lock, and Python 3.11+ as python3. Serve the folder with any static server,
# e.g. `python3 -m http.server -d target/web`, and open http://localhost:8000.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
out=target/web
dev=0
wasm_opt=0
args=()
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out=$2; shift 2 ;;
        --dev) dev=1; args+=("$1"); shift ;;
        --wasm-opt) wasm_opt=1; shift ;;
        *) args+=("$1"); shift ;;
    esac
done

rune_manifest=$(cargo metadata --format-version 1 --manifest-path crates/app/Cargo.toml |
    python3 -c 'import json,sys; print(next(p["manifest_path"] for p in json.load(sys.stdin)["packages"] if p["name"] == "rune"))')
rune_src=$(cd "$(dirname "$rune_manifest")/../.." && pwd)

want=$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/version = |"/, ""); print; exit }' Cargo.lock)
have=$(wasm-bindgen --version 2>/dev/null | awk '{ print $2 }' || true)
if [ "$have" != "$want" ]; then
    echo "web-build: needs wasm-bindgen-cli $want (found ${have:-none}):" >&2
    echo "  cargo install wasm-bindgen-cli --version $want --locked" >&2
    exit 1
fi

if [ $dev -eq 0 ]; then
    args+=(--size)
    if [ $wasm_opt -eq 0 ]; then
        args+=(--opt-level none)
    elif ! command -v wasm-opt >/dev/null; then
        echo "web-build: --wasm-opt needs binaryen's wasm-opt on PATH" >&2
        exit 1
    fi
fi

mkdir -p "$out"
# Rune's script writes its page only where there is none or its own; ours goes over it after.
rm -f "$out/index.html"
"$rune_src/scripts/web-build.sh" gridplanner --no-default-features --features web --out "$out" ${args[@]+"${args[@]}"}

generated=$(cat "$out/index.html")
js=$(sed -n "s/.*app\.js?v=\([0-9a-f]*\).*/\1/p" <<<"$generated" | head -1)
wasm=$(sed -n "s/.*app_bg\.wasm?v=\([0-9a-f]*\).*/\1/p" <<<"$generated" | head -1)
sed -e "s/__APP_JS__/$js/" -e "s/__APP_WASM__/$wasm/" crates/app/web/index.html >"$out/index.html"
# The icons (assets/icon/build.sh makes them): favicons, the home-screen icon and the manifest.
cp crates/app/web/favicon.ico crates/app/web/favicon.svg crates/app/web/apple-touch-icon.png \
    crates/app/web/icon-192.png crates/app/web/icon-512.png crates/app/web/icon-maskable-512.png \
    crates/app/web/site.webmanifest "$out/"
if [ -z "$js" ] || [ -z "$wasm" ]; then
    echo "web-build: couldn't find the build hashes in Rune's page; the page loads without cache busting" >&2
fi

raw=$(wc -c <"$out/app_bg.wasm" | tr -d ' ')
gz=$(gzip -9 -c "$out/app_bg.wasm" | wc -c | tr -d ' ')
echo "GridPlanner web build in $out: app_bg.wasm $raw bytes raw, $gz bytes gzip"
