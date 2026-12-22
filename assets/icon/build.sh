#!/usr/bin/env bash
# Regenerates GridPlanner's icon files from gen.py's SVGs: the macOS .icns, the app's Dock and
# window images, and the web build's favicons, touch icon and manifest images.
#
#   assets/icon/build.sh
#
# macOS only: needs Google Chrome (headless, to rasterise the SVGs exactly as browsers do),
# ImageMagick's `magick` and `iconutil`. 32 px and smaller use the simplified small art.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
chrome=${CHROME:-"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

python3 "$here/gen.py" "$here"
for name in gridplanner gridplanner-small gridplanner-macos gridplanner-small-macos gridplanner-square gridplanner-maskable; do
    "$chrome" --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 \
        --default-background-color=00000000 --window-size=1024,1024 \
        --screenshot="$tmp/$name.png" "file://$here/$name.svg" >/dev/null 2>&1
done
size() { magick "$tmp/$1.png" -filter Box -resize "$2x$2" -strip "$3"; }

# macOS bundle icon
set_=$tmp/GridPlanner.iconset
mkdir -p "$set_"
for s in 16 32; do
    size gridplanner-small-macos $s "$set_/icon_${s}x${s}.png"
    size gridplanner-small-macos $((s * 2)) "$set_/icon_${s}x${s}@2x.png"
done
for s in 128 256 512; do
    size gridplanner-macos $s "$set_/icon_${s}x${s}.png"
    size gridplanner-macos $((s * 2)) "$set_/icon_${s}x${s}@2x.png"
done
iconutil -c icns "$set_" -o "$here/GridPlanner.icns"

# the running app's icon (Dock on macOS, windows and taskbar elsewhere)
icons=$root/crates/app/icons
mkdir -p "$icons"
size gridplanner-macos 512 "$icons/dock.png"
size gridplanner 256 "$icons/window.png"

# the web build
web=$root/crates/app/web
cp "$here/gridplanner-small.svg" "$web/favicon.svg"
size gridplanner-small 16 "$tmp/f16.png"
size gridplanner-small 32 "$tmp/f32.png"
magick "$tmp/f16.png" "$tmp/f32.png" "$web/favicon.ico"
size gridplanner-square 180 "$web/apple-touch-icon.png"
size gridplanner 192 "$web/icon-192.png"
size gridplanner 512 "$web/icon-512.png"
size gridplanner-maskable 512 "$web/icon-maskable-512.png"
echo "icon: wrote $here/GridPlanner.icns, $icons/{dock,window}.png and the web icons in $web"
