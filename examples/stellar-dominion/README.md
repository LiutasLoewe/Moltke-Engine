# Stellar Dominion — Moltke Engine v1 Showcase

A compact, original space grand-strategy campaign demonstrating how multiple Moltke Engine v1 crates can be composed into one playable desktop example.

The project is inspired by the broad 4X / space-grand-strategy genre. It is not a Stellaris clone in the asset, lore, content, or data sense: it uses original names and sample content, and does not load Paradox assets, saves, APIs, or mods.

## Run

Requires Rust 1.88+.

From the repository root:

```sh
cargo run --manifest-path examples/stellar-dominion/Cargo.toml
```

Validate the example package separately:

```sh
cargo check --manifest-path examples/stellar-dominion/Cargo.toml
cargo test --manifest-path examples/stellar-dominion/Cargo.toml
```

The example is intentionally excluded from the engine workspace. Its path dependencies still point directly at the v1 crates in this repository.

## What you can do

- Inspect an eight-system galaxy with bidirectional hyperlanes and three map modes: political control, resource richness, and exploration.
- Select a star system, inspect its local resource profile, and establish colonies in connected unclaimed systems.
- Plot a science-ship route. The engine graph performs deterministic shortest-path search and the gameplay military module advances the unit along its saved order.
- Advance or pause the campaign, step one tick at a time, and change simulation speed.
- Watch energy, minerals, food, alloys, research, population, and mission progress.
- Progress through a technology tree with prerequisites.
- Review diplomatic relations and an expiring research pact with the Helios Compact.
- Resolve a scripted anomaly through a choice window. Both choices submit typed commands to the next simulation tick.
- Save and load the campaign as JSON from the top command bar.
- Open the Engine Lab to inspect live world counts, entity data, enabled modules, and the canonical state checksum.
- See a deterministic AI colonization recommendation scored with the multi-worker utility scorer.

## Engine feature tour

| Moltke crate / system | How this example uses it |
| --- | --- |
| `moltke-core` | Fixed-step clock, configurable calendar, deterministic ticks, typed and ordered commands, countries, provinces, map graph, generic entities/components, stat values, save state, canonical checksums |
| `moltke-gameplay` | Campaign orchestration and campaign saves; economy production; population needs; research prerequisites; missions; diplomacy relations and treaties; unit stacks and movement |
| `moltke-events` | Data-validated event catalog, trigger expression, pending player choice, choice effects queued as simulation commands |
| `moltke-ai` | Parallel deterministic utility scoring for candidate colonization targets |
| `moltke-presentation` | Renderer-neutral map snapshots and map-mode styling consumed by the egui view |
| `eframe / egui` | Native desktop UI, interactive map, inspector, research, empire, diplomacy, diagnostics, and event window |

## Architecture notes

The simulation is authoritative. UI controls submit typed commands for future ticks; the presentation reads world state and map snapshots. The campaign coordinator advances event evaluation, core commands, and enabled gameplay modules through the v1 campaign pipeline.

The sample uses deterministic integer values, ordered maps/sets, a seeded simulation, fixed simulation ticks, and a canonical state checksum. The checksum is a replay/desynchronization diagnostic, not a cryptographic integrity guarantee.

Campaign persistence is provided by `Campaign::to_save_json` and `Campaign::from_save_json`; the save includes the core simulation plus optional gameplay state. The event definitions are sample game content kept in the example source, not a separate user-editable content package.

## Deliberate scope

This is a showcase vertical slice, not a finished commercial-scale 4X game. The map is a fixed sample galaxy; there is no complete AI rival, ship designer, tactical combat interface, multiplayer session, mod browser, or full content-authoring workflow.

Other v1 crates are not presented as implemented features of this demo. In particular, Lua mod execution, TOML package mounting and system scheduling, imported raster-map workflows, and lockstep networking are not wired into this sample UI. They remain independent engine capabilities that can be demonstrated in separate examples or later milestones.

## Suggested next steps

1. Replace the fixed galaxy with seeded procedural generation through `moltke-map`.
2. Move systems, technologies, missions, and event definitions into a TOML content package.
3. Add a Lua event/mod sandbox panel backed by `moltke-modding`.
4. Bind the data-defined system schedule to compiled rules through `moltke-runtime`.
5. Add diplomacy actions, fleets, combat encounters, and an AI rival.
6. Add a separate lockstep demo using `moltke-net`.

All game-specific content in this directory is original sample content.
