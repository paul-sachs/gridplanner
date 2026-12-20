# GridPlanner

Plan a whole [Gridfinity](https://gridfinity.xyz) drawer in 3D: enter the drawer's inner size and your printer, drag bins in, stack them with mixed heights, and export a printable kit — a baseplate split for your bed plus every bin.

Status: early development. Not usable yet.

## Layout

- `crates/core` — drawer + plan model, grid placement, gravity stacking, support/height validation, undo/redo. No UI.
- `crates/geom` — Gridfinity part generators (baseplate, bins) and STL export.
- `crates/render3d` — the 3D scene hosted inside the [Rune](https://github.com/anomalyco/rune) UI.
- `crates/app` — the Rune desktop (and later web) app.

## Build

```sh
cargo test            # core + geom
cargo run -p gridplanner --release
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
