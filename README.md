# GridPlanner

Plan a whole [Gridfinity](https://gridfinity.xyz) drawer in 3D: enter the drawer's inner size and your printer, drag bins in, stack them with mixed heights, and export a printable kit — a baseplate split for your bed plus every bin.

Status: early development (slice 4: 3MF plates, print totals, share links and the web build).

## What works

- The layout: the drawing fills the window under a slim title bar, with the bin tray, the
  inspector (only while a bin is selected) and a title block of kit totals floating over it in the
  Blueprint theme. Every command is in the menu bar on macOS (File, Edit, View, Bin, Help), in the
  ≡ menu on the web and other platforms, and in the ⌘K command palette, which also adds bins from a
  typed size (`2x3`, `2x1x4`, `L 3x2`). Right-click a bin, or its ⋯ button, for its menu; ? lists
  the controls; the checks pill opens any problems.
- Drawer setup (click the drawer's name, or ⌘,): inner width × depth × height and headroom (mm or
  inches), printer bed preset, baseplate (print one, or already have one), where leftover space
  goes (a 3 × 3 anchor), wall gap, and pin holes under Advanced.
- A 3D drawer with 3D / Top / Side presets (⌘1–⌘3), and the same camera in the bin editor:
  - Orbit: drag empty space, or right-drag.
  - Pan: middle-drag, or ⇧-drag anywhere (⌥ still means resize, so ⌥⇧-drag resizes); two-finger
    trackpad scroll; ⇧-wheel pans sideways; arrow keys or WASD (⇧ for bigger steps).
  - Zoom: a mouse wheel, pinch, ⌘-scroll or Ctrl-scroll; + and −.
  - F frames the selected bin, or the whole drawer; 0 or Home resets the view.
  - The view's centre stays within 30 mm of the drawer, and the pan is saved with the camera.
  - What a click would pick lights up mustard under the pointer: a bin, or in the bin editor a tab,
    scoop or tool pocket. What is picked is white, and what can't be where it is is red: a tint over
    its surface and a line round what shows of it, going on faintly round what hides a picked bin.
  - Rune doesn't name the scrolling device, so a scroll counts as a trackpad when it is
    point-precise and starts with a gesture phase (or coasts as momentum). A free-spinning wheel
    sends precise deltas with no phase and zooms like a wheel. Browsers send no phases, so the
    web build goes by the event's units instead: a pixel-precise scroll (a trackpad) pans, and a
    notched wheel (line steps, or pixels in the legacy 120-per-notch steps) zooms; a trackpad
    pinch arrives as Ctrl-scroll and zooms. A free-spinning precise wheel pans there.
- Drag bins in from the palette (or click to add), drag to move with grid snapping; bins fall onto
  whatever is under them, mixed heights included. Select a bin to change its size, height or colour, or delete it (⌫, its menu, or Bin → Delete).
- Shaped bins (KrissGrab's "Crazy Grid"): the palette has an L and a U, and in the bin editor
  "Paint cells" turns cells of the bin's box off or back on (click, or drag over several). A bin
  stays in one piece with no holes; turning off a whole edge row or column shrinks its box. Walls,
  cavity and stacking lip follow the outline (outside corners rounded, inside corners filleted), every
  cell gets a standard foot, dividers are cut to the cells, and label tabs and scoops go on any
  straight stretch of its outline. An extended side grows the cells along it that are on.
  Stacking, the support check and the drop-in spot all go cell by cell. R turns the selected bin a
  quarter clockwise (its shape, extensions and dividers). Shaped bins export as their own STLs,
  named by shape (`bin-2x2x3-L.stl`, `bin-3x2x3-Z.stl`, or `-shaped`), with a cell map in the parts
  list.
- Checks: a stacked bin is supported only when every cell under it has the same top height; stacks
  taller than the drawer minus headroom turn red, with a message saying how to fix it.
- The bin editor: double-click a bin (or "Edit inside", or ↵) and the view flies in to frame it while the
  rest of the drawer fades out; the inspector shows the bin's size and insides, and a tool strip holds Wall / Paint cells, the snap, Label, Scoop and Clear. Inside a bin:
  any number of label tabs and finger scoops (on any straight outer wall or either face of a
  divider), and divider walls on a grid finer than a cell (½ cell, ¼ cell or 1 mm). Drag across the bin to draw a wall (it runs to the
  outer wall when it ends within 5 mm of one), drag a wall to move it, click it or drag it off the
  bin to delete it; drag beside the bin to orbit, and switch between Top and 3D in the
  title bar. Done or Esc flies back to the drawer. Walls keep 5 mm from the outer walls and 4 mm
  from parallel walls they overlap. Dividers and the tab stop 1 mm below the stacking lip, so bins
  still stack; bins under 2u are built plain.
- Corner fillets: no inside corner is square, since printers slow down and ring at sharp turns.
  Where dividers meet each other (T and + junctions) and the outer walls, the corner gets an
  upright fillet; dividers and outer walls flare into the floor; a shaped bin's inside corner is
  rounded inside to the fillet radius and outside by that less the wall, so the wall stays 1.2 mm
  thick round it. The radius (Off, 1, 1.5 or 2.5 mm; 1.5 by default) is the Kit panel's **Fillet**
  setting, saved with the plan, and shrinks to fit narrow compartments. Apart from that small
  outside rounding in a shaped bin's notch, a bin's outside, feet and stacking lip are unchanged.
- Rounded outside corners: a bin's upright outer corners are rounded 3.75 mm (gridfinity-rebuilt's
  radius) from the feet up through the stacking lip, extended and shaped bins included. Where two
  walls meet in an L, the bend's outside is rounded about the inside fillet's centre, by that radius
  plus the wall (1.2 mm with fillets Off), so the wall stays 1.2 mm thick round it; a wall's free end
  is rounded right across.
  Over a floating edge, fillets are trimmed to the underside like the rest of the insides; the
  raised floor there meets the walls and dividers without a floor fillet.
- Share links: **Copy Share Link** (⌥⌘C) puts a link on the clipboard that opens the whole plan in the web
  build, with no server: the plan file's compact JSON, deflated and base64url-encoded, in the
  URL's fragment (`#plan=1.…`, where `1` is the link format; the plan inside keeps its own format
  version, so links from older builds open through the same migration as old files). A busy
  drawer makes a link of about 1–2 thousand characters; past 8,000 the app warns that chat apps
  may cut it and suggests sending the plan file. Opening a link (in the web build, or with
  **Import Share Link…** and a pasted link on the desktop) imports its plan as a new project, so the
  drawer you had open is left as it was. The web build then drops the fragment from the address bar.
- Projects: every drawer is a named project in a library, and the open one saves itself as you go.
  The project's name in the title bar (or ⌘O) opens the projects list: recent projects first, each
  with a top-down thumbnail, its bin count and drawer size, and Rename, Duplicate and Delete (Undo in
  the toast brings a deleted one back). **New Project** (⌘N) starts an empty project with the same
  drawer and printer; **Save** (⌘S) writes the open project now; **Duplicate Project** (⇧⌘S) copies
  it; **Import Plan File…** (⇧⌘O) and **Import Share Link…** turn a plan file or link into a new
  project; **Export Plan File…** (⌥⇧⌘S) writes the open project as a plan file. The drawer line under
  the name opens drawer setup (⌘,). The first time a build with projects runs, the drawer you had
  autosaved becomes the first project, "Drawer".
- Undo / redo (⌘Z / ⇧⌘Z; per project, not across switches), plan files (versioned JSON; format 2 adds
  bin insides, 3 extensions into partial cells, 4 shaped bins, 5 print settings, 6 edge profiles, 7
  the corner fillet, 8 tabs and scoops anywhere, 9 tool pockets, 10 label text, 11 text turned, 12 colours,
  13 coloured text; older plans still open).
- Colours: under **Filaments** in a bin's panel, its top edge (the last 0.6, 1, 2 or 4.4 mm) and its tool
  pockets (the floor, or floor and walls, 0.8 mm deep) can each print in filament 1–4; the rest is
  filament 1. **Use for every bin** copies them to the whole drawer. In the 3MF each coloured area is a
  part of its bin with that filament number, so in the slicer you click the part and pick any filament.
  Put together the parts are the one-colour bin exactly, so fit doesn't change. Label text can have its
  own filament too: it fills the 0.6 mm engraving flush with the tab's top. The STLs are one colour, with
  text engraved.
  A plate that changes filament keeps a square clear for the slicer's prime tower; coloured bins share
  plates so that few need one. A bin too big to leave that room is flagged: turn the tower off for it.
- Export kit (⇧⌘E): pick **STL zip**, **3MF project** or **Both** in the Kit panel.
  - The STL zip has one STL per baseplate piece and per bin size, a pin-fit test, and `parts-list.txt`.
  - The 3MF is a Bambu Studio / OrcaSlicer project with every part, in its quantity, packed onto named
    plates the size of your printer's bed (5 mm between parts, quarter turns allowed, fewest plates,
    tall parts grouped). Objects are named as in the parts list. On the A1/P1/X1 preset parts keep clear
    of the P1/X1 front-left exclusion zone when they can; a full 252 × 252 baseplate piece can't.
  - For the Creator 5 Pro, A1 mini (PLA, PETG) and MK4 the 3MF names the slicer's own printer, 0.20 mm
    process and filament profiles. OrcaSlicer and Flash Studio need that to keep the plates: without it
    they pile every part round the first one. The A1/P1/X1 preset is several printers and a custom one
    has no name, so for those pick the printer in the slicer and arrange.
  - "Both" is one zip holding the STLs, the parts list and `gridplanner-kit.3mf`.
- Open in slicer (⌘P, desktop on macOS): **Open in <slicer> ▾** in the Kit panel writes the 3MF to
  `$TMPDIR/GridPlanner/<project>-kit.3mf` and opens it with `open -a`. Flash Studio, OrcaSlicer and
  Bambu Studio get the 3MF with its plates; PrusaSlicer and Cura, which ignore plates, get the STLs.
  Slicers are found by bundle ID (Spotlight, then /Applications and ~/Applications). The default is
  the one picked last (kept in `settings.json` beside the project library), else the printer maker's
  own, else Flash Studio, OrcaSlicer, Bambu Studio, PrusaSlicer, Cura. With none installed it offers
  Save 3MF Project… instead. Kits older than a day are cleared from that folder. The web build
  downloads the kit as before. `cargo run -p gridplanner --example open_in_slicer -- [plan.json]
  [flashstudio|orca|bambu|prusa|cura]` does the same without the UI.
- Print totals: the Kit panel and `parts-list.txt` list each plate with its parts, filament and rough
  print time, plus totals (parts, grams, metres, pins to cut). Material (PLA/PETG/ABS/ASA density),
  infill and wall count are settings saved with the plan. Filament is estimated by slicing each mesh
  into 0.2 mm layers (walls, 4 top / 3 bottom skin layers, sparse infill); time by a model fitted to
  OrcaSlicer 2.4's estimates for each preset printer's 0.20 mm Standard profile (typically within
  10%). A custom printer shows time as unknown. Your slicer has the real numbers.

## The baseplate

The baseplate is made the way KrissGrab's [Spacerless Gridfinity Baseplate Generator](https://makerworld.com/en/models/2213671)
makes it, so pieces are interchangeable with a frame printed from it:

- **Fit:** whole 42 mm cells fill the drawer less a wall gap (default 0.5 mm a side). The leftover
  goes evenly or all to one side per axis (Left / Even / Right, Front / Even / Back).
- **Profile:** the 0.7 / 1.8 / 2.15 mm profile cut flat at 4.2 mm, so bins sit at standard height.
- **Padding:** partial cells of the same profile. Padding of 11 mm or more gets a rim at the drawer
  wall; narrower padding is left open there, and a corner where either padding is narrow is open.
- **Split:** from the front-left, each piece takes as many whole cells as fit the bed (2 mm margin
  a side), padding included; the last takes the rest.
- **Labels:** each piece has its column/row (counted from the back-left, `1/1`) cut through a thin
  plate in its back-left cell.
- **Pins:** a tapered hole on every grid line strictly inside each seam, running into the wall arm
  2.1 mm above the floor: a 0.6 mm countersink, then 2.25 mm narrowing to 1.75 mm over 14.6 mm.
  A 20–24 mm length of 1.75 mm filament pushed into both sides holds the seam. Hole sizes are
  editable, and the kit includes `pin-fit-test.stl` (mouths 2.15–2.35 mm).

`crates/geom/tests/fixtures/krissgrab-472x363.json` holds measurements of a 472 × 363 mm frame from
KrissGrab's generator (outlines, labels, hole positions, volumes, slice areas); a test checks our
pieces against it.

If the drawer already has a baseplate, choose "I already have one": bins are still laid out on the
same grid and padding, and the kit is bins only.

Bins are gridfinity-rebuilt-style boxes: 41.5 mm per cell, 7 mm units, standard feet and a
4.4 mm stacking lip. Dividers are 1.2 mm walls; a label tab reaches 14 mm out from its wall with
a 45° underside (prints without supports); a scoop is a fillet of up to 12 mm radius. With the
Label or Scoop tool the walls it can use light up, and a ghost shows what a click adds: mustard
with its width, or red with the reason on the hint line. A click finds the nearest wall within
about 28 screen points (over the rim, past a wall's end), takes the compartment's wall less what
other tabs already cover there, and snaps its ends to corners and dividers. A tab or scoop under
the pointer lights up, and a click anywhere on it picks it, with the Wall tool too (a drag from
there still draws a wall); only the Label tool over a scoop adds a label instead. So a click never
adds a second scoop over one: put it beside and drag it over. Drag one to slide it
along the wall or its end to resize it (ends also line up with other tabs' and scoops' ends);
the arrow keys nudge the picked one 1 mm (⇧ 5 mm) and ⌥-arrows resize it; ⌫ or the right-click
menu deletes it. Ends run into a corner or stay at least 5 mm from it. Scoops may overlap each
other (on one wall they join; round a corner they meet in a continuous scoop) and a tab may
stand over a scoop, but tabs can't overlap each other or stand in front of a divider.
`cargo run -p gridplanner --example hover_reach` measures how forgiving placing is. "Add Label Tab" / "Add Scoop" in
⌘K, the Bin menu and the right-click menu add one where it fits first. Plans from before format 6
keep their tab on the back wall and scoop on the front wall. The kit names bins by their insides,
e.g. `bin-2x2x6-3div-tab-scoop.stl` or `bin-2x1x3-2tab.stl`.

Label text: pick a tab and type in the inspector's field, or double-click the tab (or ↵ with it
picked). One line of up to 40 characters is engraved 0.6 mm deep, so nothing sticks up under a
stacked bin; it reads right way up from the side the tab faces and is centred on what shows of the
tab beside the lip. Capitals are 6 mm tall, or as small as 3.5 mm to fit. Text that would have to
be smaller, or has characters the font lacks, is left off: the field, the checks and the parts list
say why. The ↻ button beside the field (or R with a tab picked, or Rotate Label Text in ⌘K and the
Bin menu) turns the text a quarter clockwise. Sideways it runs across the tab's 14 mm, so only about
4 characters fit on an outer wall and 5 on a divider. Turning the bin keeps the text as it is on its
tab, and bins whose text is turned differently are separate parts. Letters keep crisp edges where every
other edge is rounded. The preview draws them darker; the exported part is one colour unless the text has
a filament of its own (see Colours). The kit adds the text to the name, e.g. `bin-2x1x3-tab-screws.stl`. The font
is Barlow Semi Condensed Bold, cut down to Latin ([crates/geom/font](crates/geom/font/README.md)).

Tool pockets: "Add pocket from SVG…" in the bin editor's inspector (also ⌘K, the Bin menu and the
right-click menu), or an SVG dropped on the view, reads a traced tool outline: Tracefinity's
`tool.svg`, Tooltrace or an Inkscape drawing in mm or px with a viewBox (polygons, paths with curves
and arcs, rects, circles, transforms; shapes filled white are holes through the tool and stand as
islands). Open paths and files with several separate outlines are turned away with the reason. The bin fills solid to 1 mm under its lip and
the outline, grown by a clearance (0.5 mm by default), is cut 12 mm deep (it stops at the bin's
floor, which stays 1.2 mm thick: the depth stepper stops there and says so). Every pocket has at least one finger hole, 20 mm across by default and centred on the
pocket's edge, that goes 3 mm deeper than the pocket where the floor allows. Drag a pocket to move
it (half-millimetre steps; its middle snaps to the bin's middle lines and its edges to the walls'
clearance within 2 mm) and a finger hole to slide it round the edge; a pocket dragged into a wall
or another pocket draws red with the reason on the hint line, and is refused on release; the inspector sets depth, clearance, turn, finger
hole size, adds finger holes (the last one can't be removed) and deletes the pocket. With no bin
picked, the pocket gets a new bin sized for it. A pocket that already runs into the walls (a bin
made smaller) shows red and is cut short there; it never cuts the walls or floor. The kit names such bins by the tool, e.g.
`bin-4x1x4-pocket-wrench.stl`.

Bins can also grow into the frame's partial cells (KrissGrab's spacerless extensions): push a bin
one cell past a padded edge, ⌥-drag its side out to the plate's edge, or step its width/depth past
the last whole cell. It then extends by exactly the padding's width, with its own feet in each
partial cell at least 7 mm wide (shaped like a whole cell's, so they seat in rimmed, open and
corner partial pockets alike, and nest in the lip of an extended bin below). An extended bin is
held only where every cell under it, partial cells included, is filled at its level. Its dividers are
measured across the whole footprint, so they can split the extension too; when an extension comes or
goes, dividers stay put and walls that met the outer wall follow it.

Each extended side can also **float** over its partial cell instead of standing in it (KrissGrab's
floating extensions): in the bin editor's Edges section pick Straight, Chamfer (30–75°), Cove (a
radius that turns to 45°) or Step (a flat underside at a height). A floating side has no feet in its
partial cells and needs nothing under them, so it clears a drawer wall's slope, fillet or lip, and a
stacked bin can overhang a lower one. Its underside starts at the body's bottom (4.75 mm, above the
4.2 mm frame) on the last whole cell's line and rises outward; the cavity floor follows it 1.2 mm
above, and the profile is capped flat 4 mm under the bin's top. Where the underside comes in, its
corners with the standing sides stay rounded 3.75 mm (the cavity's with them, so the wall keeps its
thickness); where two floating sides meet, the corner starts as a sharp hip and rounds out as it
rises (a cone, like the feet's corners), so it is never flatter than the profiles. Chamfers of 45° or more and coves print
without supports; the editor and parts list say when a profile doesn't (a shallow chamfer, a flat
over 5 mm, or a bin too short for the slope: a 45° edge over 26 mm needs 5u). Files are named by
profile, e.g. `bin-1x2x5-r9-b26c45.stl` (c chamfer angle, v cove radius, s step height).

In the 3D view, drag a bin to move it; hold ⌥ and drag a side to resize it or the top to change its
height.

## Layout

- `crates/core` — drawer + plan model, grid placement, gravity stacking, support/height validation, undo/redo. No UI.
- `crates/geom` — Gridfinity part generators (baseplate, bins), STL and 3MF export, plate packing and print estimates.
- `crates/render3d` — the 3D scene hosted inside the [Rune](https://github.com/anomalyco/rune) UI.
- `crates/app` — the Rune app, desktop and web (`web.rs` holds the browser side).

## Build

```sh
cargo test                                   # core + geom
cargo run -p gridplanner --release           # the app
cargo run --release -p gridplanner-geom --example kit -- [plan.json] [out-dir]   # a kit without the UI

# Small native macOS build (~9.6 MB with headless tooling):
cargo build --profile release-lean -p gridplanner --no-default-features --features lean,tooling
```

As a macOS app: `scripts/mac-app.sh` builds it (`--release` unless you pass other cargo flags) and
installs `~/Applications/GridPlanner.app` with its icon through Rune's `scripts/mac-app` (ad-hoc
signed, not notarized).

The icon is drawn in [`assets/icon/gen.py`](assets/icon/gen.py) as SVG: a drawer plan on the
blueprint sheet, with simplified art for 32 px and below. `assets/icon/build.sh` (macOS: Chrome,
ImageMagick, `iconutil`) regenerates `GridPlanner.icns`, the running app's Dock and window images in
`crates/app/icons/`, and the web build's favicons, touch icon and manifest images in `crates/app/web/`.

Headless (debug builds include Rune's tooling): `target/debug/gridplanner --snap out.png --scene issues`,
`--tree tree.json`, or `--script crates/app/scripts/demo.json --size 1600x1000 --video demo.mp4` (add
`--features keys-overlay` and `--pointer` to show the pointer). The demo script tours the app at that
window size: tray drop, move, ⌥-resize, rotate, the bin menu, ⌘K, pan and zoom, the bin editor,
drawer setup, export and undo. The other scripts there predate the current layout's coordinates.

## Web build

The same app runs in the browser over WebGPU (current Chrome and Edge; Safari 26+; Firefox where
WebGPU is on). Browsers without WebGPU get a "needs WebGPU" page instead of a blank 3D view.

```sh
scripts/web-build.sh                      # → target/web (about 5 MB of wasm gzipped)
python3 -m http.server -d target/web      # then open http://localhost:8000
```

It needs the `wasm32-unknown-unknown` target (`rust-toolchain.toml` adds it), `wasm-bindgen-cli`
at the version in `Cargo.lock` (`cargo install wasm-bindgen-cli --version <it> --locked`; the
script checks), and Python 3.11+ as `python3`. The script
runs Rune's own `web-build.sh` (from the Rune checkout Cargo fetched, so it always matches the pinned
rev) with the app's lean `web` feature set and Rune's `--size` preset, then puts our page
([`crates/app/web/index.html`](crates/app/web/index.html)) over Rune's. Pass `--dev` for a fast
debug build. It skips binaryen's `wasm-opt`: on this app `-Oz` took 70–100 s on CI and Rune always
threw its output away because it compressed worse. `--wasm-opt` tries it anyway (needs `wasm-opt` on `PATH`). CI builds it on every push and uploads it as the `gridplanner-web` artifact.

On the web:

- The project library lives in the browser's IndexedDB (database `gridplanner`; localStorage under
  `gridplanner.lib.*` where IndexedDB isn't available). The open project is also kept in
  localStorage (`gridplanner.session`, where builds before projects autosaved) so the page shows it
  at once while the library loads; an unreadable one is kept aside as `gridplanner.session.unreadable`.
- Export Plan File… downloads `<project name>.gridplan.json`; Export kit… downloads the zip or the
  3MF; Import Plan File… is the browser's file picker.
- A share link is imported as a new project on load, and when a new link is pasted into the address
  bar of an open tab.

`.github/workflows/pages.yml` publishes the build to GitHub Pages. It only runs by hand ("Run
workflow" on the Actions tab) and needs Settings → Pages → Source set to "GitHub Actions".

## Development

`rune dev` rebuilds the app as you edit. Install the Rune CLI at the same Rune rev as `Cargo.toml`, and
optionally Dioxus CLI 0.7.10 for live hot patching (both go to `~/.cargo/bin`, no sudo; keep it on your `PATH`):

```sh
cargo install --locked --git https://github.com/anomalyco/rune --rev b1d08e2078e80f414c979753979c81c29070b94c rune-cli
cargo install --locked dioxus-cli --version 0.7.10   # optional: enables hot patching
cd crates/app && rune doctor                         # checks dx, the `hot` feature, profile and pins
```

Run it from the app crate (the workspace root has no package):

```sh
cd crates/app
rune dev                  # hot patching when dx 0.7.10 is installed, else watch-and-restart
rune dev --mode hot       # require hot patching (fails without dx)
rune dev --mode restart   # always rebuild and relaunch
```

- **Hot mode** (macOS/Linux with dx 0.7.10): edits to function bodies in the files listed in
  [`crates/app/rune.toml`](crates/app/rune.toml) (`lib.rs`, `panels.rs`, `input.rs`, `view3d.rs`, `commands.rs`, `theme.rs`) patch into
  the running window in about a second, keeping the plan, selection and camera. Changes to types, `State`
  fields, signatures, `main.rs`, other crates or `Cargo.toml` trigger a rebuild and relaunch automatically.
  The first hot build takes a couple of minutes; it uses its own `rune-hot` profile and the `hot` feature.
- **Restart mode** (no dx, Windows, or `--mode restart`): every save rebuilds with `cargo run` and relaunches.

Either way the relaunched app comes back to the same plan and camera: the app autosaves the open project (drawer,
bins, camera) about half a second after each change into the project library in the platform app-data dir
(`GridPlanner/` in `~/Library/Application Support` on macOS, `$XDG_DATA_HOME` or `~/.local/share` on Linux,
`%APPDATA%` on Windows): `library.json` is the index (names, times, thumbnails; its own format version) and
`projects/<id>.json` holds each project's plan and camera. `rune dev` also hands the live state to the
relaunched process. Set `GRIDPLANNER_LIBRARY=<dir>` to use another library. On its first run with projects
the app moves the old autosave (`GridPlanner/session.json`, or `GRIDPLANNER_SESSION=<path>`) into the library
as the first project and leaves the file where it was. An index the app can't read (corrupt, or written by a
newer version) is kept as `library.json.unreadable` and the list is rebuilt from `projects/`, so no project is
lost. Headless runs (`--snap`, `--scene`, `--script`) neither read nor write the library.

Caveats:

- dx patches only the binary's own crate, so under `--features hot` `main.rs` compiles the app modules into
  the binary instead of linking the library. Edits to `core`, `geom` and `render3d` always restart.
- dx must be exactly 0.7.10; it will suggest `dx self-update`, which breaks the pin (set `RUNE_DX` or
  `RUNE_DX_UNPINNED=1` to try another build at your own risk).
- Selection and undo history aren't saved across a plain relaunch, only the plan and camera.
- `--features hot` and the `rune-hot` profile are dev-only; `cargo build --release` doesn't use them.

### Fast loops

Which command for what. Rebuild times are from Paul's M1 Max after a one-line edit in `crates/app`.

| What you're doing | Command | Rebuild after an app edit |
|---|---|---|
| Working on the app | `cd crates/app && rune dev`, or `cargo run -p gridplanner` | about 2 s (or a hot patch in about 1 s) |
| Core or geom logic | `cargo test` (core + geom) | about 2 s to build, 2 s to run |
| Trying it at release speed | `cargo run -p gridplanner --profile dev-release` | about 2–3 s |
| A native build to ship or share | `cargo build -p gridplanner --release` | about 75 s (thin LTO, one codegen unit) |
| Web, trying things | `scripts/web-build.sh --dev --out target/web-dev` | about 6 s |
| Web, as CI and Pages build it | `scripts/web-build.sh` | about 10 s |

- Debug builds (`cargo run`/`build`, `rune dev` restart mode, `cargo test`) compile our four crates unoptimised
  with full debug info, so they rebuild fast and step cleanly in a debugger, and compile dependencies (Rune,
  boolmesh, …) once at `opt-level = 1` without debug info. The debug app draws frames about twice as fast as
  with unoptimised dependencies, the geom tests run about 3x faster, and `target/debug` is about 1.7 GB
  instead of 4.3 GB. To step into a dependency, give it debug info for one build:
  `cargo run -p gridplanner --config 'profile.dev.package.rune-runtime.debug=true'`.
- `rune dev`'s hot mode keeps dependencies unoptimised (`[profile.rune-hot.package."*"]`): its builds bypass
  sccache, and optimising them would add about 2 minutes to each worktree's first hot build.
- `dev-release` is `release` without LTO, with 16 codegen units and incremental builds: release speed, an
  edit relinks in seconds, but the binary is about 18% larger. Use `--release` (or `release-lean`) for
  anything you hand to someone.
- A fresh worktree's first debug build takes about 12 s with the shared sccache warm (below). The first build
  after a toolchain or profile change compiles everything once (about 2 minutes).

### Build cache

Worktrees keep their own `target/`, and a machine-wide [sccache](https://github.com/mozilla/sccache) shares
compiled dependencies across all of them, so a fresh worktree's first `cargo build -p gridplanner` takes about
15 s instead of about a minute. The setup is user-level, not part of this repo:

```sh
brew install sccache
printf '[build]\nrustc-wrapper = "/opt/homebrew/bin/sccache"\n' >> ~/.cargo/config.toml
```

- The cache cap (20 GiB, oldest entries evicted first) is set in `~/Library/Application Support/Mozilla.sccache/config`.
  `sccache -s` shows hits and size.
- `rune dev` hot builds already bypass sccache (`RUSTC_WRAPPER=""`). If you run `dx` directly, or want to skip
  the cache for one command, use `RUSTC_WRAPPER= cargo …`.
- Don't point several worktrees at one shared `CARGO_TARGET_DIR` or `build.build-dir`. Cargo keys workspace
  crates by their path relative to the workspace and checks freshness by mtime, so another branch's build can be
  reported as fresh and you get a stale binary.
- Delete `target/` when you finish with a worktree. `~/.local/bin/cargo-target-sweep [--dry-run] [--days N]`
  removes `target/` dirs under `~/.capy/worktrees` whose worktree hasn't changed in N days (default 3, or 1 day when
  less than 30 GB is free). A LaunchAgent (`com.psachs.cargo-target-sweep`) runs it twice a day.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
The label font in `crates/geom/font` is under the [SIL Open Font License 1.1](crates/geom/font/OFL.txt).
