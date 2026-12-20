# GridPlanner

Plan a whole [Gridfinity](https://gridfinity.xyz) drawer in 3D: enter the drawer's inner size and your printer, drag bins in, stack them with mixed heights, and export a printable kit — a baseplate split for your bed plus every bin.

Status: early development (slice 2: dividers, label tabs and scoops).

## What works

- Drawer setup: inner width × depth × height and headroom (mm or inches), printer bed preset
  (Bambu A1 mini, A1 / P1 / X1, Prusa MK4, custom).
- A 3D drawer: orbit (drag empty space or right-drag), zoom (scroll / pinch), 3D / Top / Side presets.
- Drag bins in from the palette (or click to add), drag to move with grid snapping; bins fall onto
  whatever is under them, mixed heights included. Select a bin to change its size or delete it.
- Checks: a stacked bin is supported only when every cell under it has the same top height; stacks
  taller than the drawer minus headroom turn red, with a message saying how to fix it.
- The bin editor: double-click a bin (or "Edit bin") and the view flies in to frame it while the
  rest of the drawer fades out; the left panel shows the bin's size and insides. Inside a bin: a
  label tab along the back wall, a finger scoop along the front wall, and divider walls on a grid
  finer than a cell (½ cell, ¼ cell or 1 mm). Drag across the bin to draw a wall (it runs to the
  outer wall when it ends within 5 mm of one), drag a wall to move it, click it or drag it off the
  bin to delete it; drag beside the bin to orbit, and switch between Top-down and 3D in the
  toolbar. Done or Esc flies back to the drawer. Walls keep 5 mm from the outer walls and 4 mm
  from parallel walls they overlap. Dividers and the tab stop 1 mm below the stacking lip, so bins
  still stack; bins under 2u are built plain.
- Undo / redo (⌘Z / ⇧⌘Z), save and open plans (versioned JSON; format 2 adds bin insides, and
  format 1 plans still open).
- Export kit: a zip of STLs for every baseplate piece and every bin size, a pin-fit test, plus `parts-list.txt` with the pin count.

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
4.4 mm stacking lip. Dividers are 1.2 mm walls; the label tab reaches 14 mm out from the back wall
with a 45° underside (prints without supports); the scoop is a fillet of up to 12 mm radius. The
kit names bins by their insides, e.g. `bin-2x2x6-3div-tab-scoop.stl`.

## Layout

- `crates/core` — drawer + plan model, grid placement, gravity stacking, support/height validation, undo/redo. No UI.
- `crates/geom` — Gridfinity part generators (baseplate, bins) and STL export.
- `crates/render3d` — the 3D scene hosted inside the [Rune](https://github.com/anomalyco/rune) UI.
- `crates/app` — the Rune desktop (and later web) app.

## Build

```sh
cargo test                                   # core + geom
cargo run -p gridplanner --release           # the app
cargo run --release -p gridplanner-geom --example kit -- [plan.json] [out-dir]   # a kit without the UI

# Small native macOS build (~9.6 MB with headless tooling):
cargo build --profile release-lean -p gridplanner --no-default-features --features lean,tooling
```

Headless (debug builds include Rune's tooling): `target/debug/gridplanner --snap out.png --scene issues`,
`--tree tree.json`, or `--script crates/app/scripts/demo.json --video demo.mp4` (add
`--features keys-overlay` and `--pointer` to show the pointer).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
