# GridPlanner

Plan a whole [Gridfinity](https://gridfinity.xyz) drawer in 3D: enter the drawer's inner size and your printer, drag bins in, stack them with mixed heights, and export a printable kit — a baseplate split for your bed plus every bin.

Status: early development (slice 1: drawer in, printable kit out).

## What works

- Drawer setup: inner width × depth × height and headroom (mm or inches), printer bed preset
  (Bambu A1 mini, A1 / P1 / X1, Prusa MK4, custom).
- A 3D drawer: orbit (drag empty space or right-drag), zoom (scroll / pinch), 3D / Top / Side presets.
- Drag bins in from the palette (or click to add), drag to move with grid snapping; bins fall onto
  whatever is under them, mixed heights included. Select a bin to change its size or delete it.
- Checks: a stacked bin is supported only when every cell under it has the same top height; stacks
  taller than the drawer minus headroom turn red, with a message saying how to fix it.
- Undo / redo (⌘Z / ⇧⌘Z), save and open plans (versioned JSON).
- Export kit: a zip of STLs for every baseplate piece and every bin size, a pin-fit test, plus `parts-list.txt` with the pin count.

## The baseplate

A spacerless baseplate fills the drawer: whole 42 mm cells, centred, with the leftover absorbed by
padding on the edge pieces. It splits on cell boundaries into as few pieces as fit the bed. Each
piece is a plain frame with the standard 0.7 / 1.8 / 2.15 mm profile (4.65 mm tall), so bins sit at
standard height. Pieces join the way KrissGrab's Spacerless generator does it: a tapered hole on
every grid line that crosses a seam, running into the wall arm 2.1 mm above the floor, with a 0.6 mm
countersink, then narrowing from 2.25 mm to 1.75 mm over 14.6 mm. A 20–24 mm length of 1.75 mm
filament pushed into both sides holds the seam. The hole sizes are editable per drawer, and the kit
includes `pin-fit-test.stl` (mouths 2.15–2.35 mm) to tune them for your printer.

If the drawer already has a baseplate, choose "I already have one": bins are still laid out on the
same grid and padding, and the kit is bins only.

Bins are plain gridfinity-rebuilt-style boxes: 41.5 mm per cell, 7 mm units, standard feet and a
4.4 mm stacking lip.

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
