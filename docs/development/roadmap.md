# Development roadmap

## Milestone 1 — Deterministic core

**Implemented:** fixed-step simulation, host pacing clock, configurable tick-to-calendar mapping, ordered commands, seeded RNG, canonical state checksum, JSON replay/verification API, version 6 saves with versions 3–5 read compatibility, genre-neutral entities and typed component fields, generic graph, Dijkstra/A*, fixed-point modifiers, and a data-defined deterministic phase/dependency schedule registry.

**Implemented:** `moltke-runtime` binds scheduled IDs to Rust handlers, gives each system a deterministic state/tick/ID-derived random stream, collects typed commands against a shared immutable snapshot, and commits the bounded command batch before advancing. Planning errors leave the queue and tick unchanged.

**Still required:** route all gameplay/event updates through the general runtime API and measure the 100,000-node / 1-million-object performance target.

## Milestone 2 — Content and event runtime

**Implemented:** TOML parsing, game/mod manifests, deterministic transitive mod ordering, layered virtual files with override diagnostics, localization fallback, Lua 5.4 isolated command chunks, serializable pending events, bounded triggers, named opt-in on-action hooks, once/cooldown behavior, event options, and command-based effect scheduling.

**Implemented addition:** player-invoked decisions have TOML definitions, validated triggers and ordered effects, once/cooldown history, deterministic next-tick command scheduling, and serializable per-player usage history.

**Still required:** richer schema diagnostics, coordinated live catalog reload, and comprehensive command validation against a loaded game definition. Decision use history is included in campaign saves. The VFS supports atomic package-layer replacement and exposes a deterministic non-cryptographic fingerprint of the effective content tree for compatibility checks.

## Milestone 3 — Maps, gameplay, and AI

**Implemented:** PNG/BMP RGB region import, grayscale heightmap reading, adjacency graph creation, seeded grid generation, initial diplomacy/relations/treaties/warscore, resource stockpiles and production rules, population needs/ideology shares, unit movement/supply consumption, campaign save bundling, deterministic parallel utility scoring, and a fixed campaign tick order coordinating event evaluation, core commands, and enabled gameplay modules. Economy tick updates are staged before inventory changes are committed.

**Implemented additions:** trade-route stock movement with shared, configurable per-edge capacity, battle resolution tied to warscore, technology prerequisite/progress state, mission progress state, and observer/performance measurement types. Peace offers can include validated territory transfers between opposing war sides; acceptance checks every transfer before applying any, and generic node ownership is campaign-saveable. The modules advance in the fixed gameplay phase.

**Still required:** supply-flow modeling, government/cores/buildings, complete pops and ideology simulation, richer AI candidate generation, and simulation-integrated system registration.

## Milestone 4 — Renderer, UI, tools, and reference game

**Implemented interface:** renderer-neutral graph snapshots, ordered tag-driven map-mode styles, typed UI field values, and bounded nested tooltip data in `moltke-presentation`.

**Implemented additions:** dependency-free SVG map preview export, campaign observer-frame recording, and `moltke-app`, a native egui map shell with live tick controls, map modes, province/country inspection, and JSON scenario editing (province creation, bidirectional map connections, owner/stability/start-value editing).

**Implemented addition:** `moltke-renderer` builds stable top-down or isometric edge meshes and compact node instances from immutable map snapshots, culls off-screen graph geometry after camera transforms, then encodes visible geometry through a `wgpu` 27 render pipeline. The desktop app selects eframe's WGPU backend and composes this renderer through egui's custom paint callback. Its map viewport supports drag-to-pan and cursor-anchored wheel zoom. It reuses GPU buffers; the host retains device, surface, submission, and presentation ownership.

**Still required:** province-border polygon and raster/heightmap rendering, spatially indexed culling and large-map GPU buffer batching, live diplomacy/economy/research overlays, full data-driven widget layout, in-game console, observer/headless app, and a complete reference campaign with independently licensed content. The current GPU renderer draws positioned graph nodes and links only.

## Milestone 5 — 1.0 hardening

**Implemented:** tag-driven GitHub Actions release workflow that validates tests/format/Clippy, builds native Windows x86-64, Linux x86-64, and macOS ARM64 app binaries, and publishes portable archives with documentation and example mods.

**Implemented:** save compatibility tests for formats 3–5, upgrade-on-write coverage, replay JSON round-trip/checkpoint and unsupported-version checks, and campaign save round-trip/version validation.

**Implemented:** a reproducible third-party Cargo license inventory, checked in CI and included in desktop release bundles.

**Still required:** 8 GB device qualification with a 5 GB engine-process ceiling, sustained 10 full ticks/s on the documented 8-core Windows reference PC, signed/notarized binaries and OS-native installer formats, and public modder/developer documentation.

Online multiplayer follows 1.0. Replays and state hashes are available as foundations; cross-machine lockstep support is not claimed.

**Lockstep foundation:** `moltke-net` enforces bounded per-peer command batches and all-peer tick barriers, then records/verifies bounded state-hash history. It is transport-independent and does not implement sockets, peer authentication, rollback, or desync recovery. Online multiplayer remains post-1.0.

## Release gates

- Workspace compilation and Clippy must pass on Windows CI; a Linux compile job can guard portability.
- Add deterministic scenario/replay checks for same-seed runs and different AI worker counts before claiming determinism across builds.
- Validate malformed TOML, Lua command output, map imports, and saves before loading user content.
- Run the exact stress scenario at the selected 8 GB/8-core device limit and publish hardware/build details with measurements.
- Keep the README and GitHub language classification aligned with tracked files; the repository contains no Godot project or GDScript source.
