# Moltke Engine

Moltke is an independent Rust engine foundation for genre-agnostic strategy and world-simulation games. Its authoritative simulation is separate from presentation, and game rules are supplied through optional modules and data-driven content.

The 1.0 direction is a complete engine workflow for an original reference strategy game. Moltke does not load Paradox game data, saves, or APIs. Windows x64 is the first release target. The project is MPL-2.0.

## Implemented foundation

- Fixed integer simulation ticks and a host-side fixed-step pacer with pause, speed scaling, and bounded catch-up batches.
- Configurable calendar conversion from ticks to hours, days, months, and years.
- Stable command ordering, seeded SplitMix64 randomness, canonical state checksums, and versioned command replays.
- Generic directed map graphs with deterministic Dijkstra/A*, integer costs, and precomputed dynamic-cost overrides.
- RGB province-map and grayscale heightmap import, region adjacency construction, and seeded grid generation.
- Generic fixed-point stats and source-attributed modifiers with expiry and derived-value caching.
- Generic ordered entity storage with tags and typed component fields for integer, fixed-point, boolean, text, and entity-reference data.
- Bounded trigger expressions, saved pending event choices, data-defined decisions with once/cooldown history, and deterministic command-based effects.
- Version 6 JSON simulation saves with migration from versions 3 through 5.
- TOML package manifests, stable dependency resolution, a layered virtual filesystem, override diagnostics, and localization fallback.
- A deterministic TOML system schedule, validated Rust runtime handlers, and a content fingerprint covering effective mounted paths, sources, and bytes.
- Lua 5.4 command execution against read-only country/province snapshots, isolated VMs without file, process, or clock access, a fixed table iteration order, memory caps, and instruction budgets.
- Initial optional diplomacy, economy, population, and unit-movement state, plus deterministic parallel utility scoring.
- Optional trade-route logistics, deterministic battle resolution, peace offers with territorial transfer terms, technology prerequisites, mission progress, and observer/performance measurement types.
- `Campaign::advance_tick` coordinates event evaluation, core commands, and enabled gameplay modules in a fixed phase order. Economy changes are planned before commit so arithmetic errors do not leave partial production or population consumption.
- Renderer-neutral graph snapshots, ordered tag-driven map modes, typed UI fields, and bounded nested tooltips.

## Workspace

- `moltke-core`: authoritative state, ticks, commands, graph, modifiers, events, saves, and replays.
- `moltke-content`: TOML parsing, package resolution, virtual files, and localization.
- `moltke-modding`: Lua 5.4 sandbox and typed command bridge.
- `moltke-events`: event and decision catalogs, trigger evaluation, player choices, cooldown history, and effect scheduling.
- `moltke-map`: RGB/heightmap import and procedural grid generation.
- `moltke-gameplay`: optional diplomacy, generic territory ownership, economy, population, military movement, and campaign saves.
- `Campaign::advance_tick`: deterministic orchestration across events, the core tick, and gameplay modules.
- `moltke-ai`: deterministic utility scoring and command ordering.
- `moltke-presentation`: renderer-neutral map snapshots and data-bound UI payloads.
- `moltke-renderer`: surface-independent `wgpu` 2D/isometric graph rendering for immutable map snapshots, composed in the desktop app through an egui paint callback.
- `moltke-runtime`: validates Rust system handlers against the TOML schedule, plans each handler against one immutable snapshot, and queues the resulting typed command batch for the next tick.
- `moltke-app`: WGPU-backed `eframe` desktop shell with interactive map modes, tick controls, province inspection, JSON map/scenario editing, viewport-culled GPU graph maps, drag-to-pan, and cursor-anchored wheel zoom.
- `moltke-net`: transport-independent lockstep coordinator with peer input barriers and bounded state-hash verification history. It does not provide socket transport or rollback.

## Build

Requires Rust 1.88 or newer (the Lua 5.4 bindings set this minimum). From the repository root:

```sh
cargo check --workspace --all-targets
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

Lua 5.4 is built from source through the vendored `mlua` feature. PNG and BMP decoding is provided by the map-import crate.

## Desktop release bundles

The `Desktop Release` GitHub Actions workflow validates the workspace and builds native release binaries for Windows x86-64, Linux x86-64, and macOS ARM64. It packages the executable together with this README, the project license, the generated third-party license inventory, documentation, and all current examples (including the example mods and game data). Windows downloads are portable ZIP bundles; Linux and macOS downloads are `.tar.gz` bundles. Linux users need compatible system graphics/windowing libraries. macOS bundles are currently unsigned and not notarized. Regenerate the dependency inventory after changing `Cargo.lock` with `python scripts/generate_third_party_licenses.py`.

Push a version tag matching the workspace version (for example, `v0.1.0`) to create a GitHub Release with all platform bundles attached. Before a future `v1.0.0` tag, update `[workspace.package].version` and `Cargo.lock` to `1.0.0`. Running the workflow manually builds downloadable CI artifacts without publishing a release. These are portable bundles, not OS-specific setup-wizard installers. The current repository has no separate external asset directory; UI fonts are embedded and all current game/mod sample content is under `examples/`.

## 1.0 status

This is an early, incomplete engine foundation. `moltke-renderer` draws graph nodes and links through the desktop app's WGPU paint callback; it does not yet draw province polygons or terrain rasters. The shell and scenario editor are prototypes, not a complete authoring suite. Full logistics and economy, configurable combat, production mission/research content, observer tooling, a complete reference game, the 8 GB memory target, and the 10-ticks/s stress target remain unfinished. The lockstep crate is a coordination primitive only; production online multiplayer remains planned after 1.0.

The tracked repository contains Rust engine code and no Godot project or GDScript source. Lua is reserved for mod behavior.

Run the interactive desktop shell with `cargo run -p moltke-app`. The editor can add provinces, connect borders, edit owners/stability/start values, and save/load scenarios as JSON.

See [the architecture overview](docs/architecture/overview.md), [rendering interface](docs/architecture/rendering.md), [modding design](docs/architecture/modding-and-scripting.md), and [development roadmap](docs/development/roadmap.md).
