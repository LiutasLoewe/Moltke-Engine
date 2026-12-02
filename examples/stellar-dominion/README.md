# Stellar Dominion — Moltke Engine v1 Showcase

A native, original space grand-strategy / 4X vertical slice demonstrating how the Moltke Engine v1 crates compose into one campaign. The game loop covers galaxy generation, exploration, colonization, empire growth, economy, research, diplomacy, missions, fleet movement, events, logistics and a deterministic combat encounter.

This is an original genre-inspired sample, not a reproduction of Stellaris assets, story, databases, saves, APIs, or mods.

## Run

Requires Rust 1.88+.

From the repository root:

```sh
cargo run --manifest-path examples/stellar-dominion/Cargo.toml
```

Validate and test the isolated example package:

```sh
cargo check --manifest-path examples/stellar-dominion/Cargo.toml
cargo test --manifest-path examples/stellar-dominion/Cargo.toml
```

The example is intentionally excluded from the engine workspace. Its path dependencies point directly at the v1 crates in this repository; it does not change the workspace's engine crate list or root lockfile.

## Playable features

- **Procedural galaxy:** a seed-driven 4×3 starfield, generated terrain classes, system-specific energy/mineral/science yields, varied system names, terrain-weighted hyperlane costs, and optional long-range lanes. The grid generator guarantees a connected base graph; the terrain profile decides the extra routes.
- **New Galaxy:** generate a new campaign from the next seed. The seed is stored in a generic campaign entity and restored with the campaign save.
- **Galaxy map:** political, resource and exploration overlays; selectable systems; hyperlane visualization; system intelligence inspector.
- **Expansion:** establish colonies in connected unclaimed systems, pay energy/minerals, and add new system-specific production rules.
- **Economy and population:** energy, minerals, food and alloys; deterministic production rules; food needs for population groups; system-dependent research income.
- **Research:** technology progress, prerequisites and completion.
- **Exploration:** plot a science-ship route using graph shortest-path search; the military module advances the saved movement order on campaign ticks.
- **Diplomacy and rival AI:** the Helios Compact is a persistent autonomous empire with its own energy, minerals, food, alloys, populations, research tree and patrol fleets. Every third simulation tick it ranks expansion, industry, research, fleet construction and diplomatic outreach with `moltke-ai::rank_candidates`, then commits its selected directive through typed core commands. Its stockpiles and AI directives live in the campaign save.
- **Missions:** a survey-the-frontier directive with progress.
- **Fleet command:** inspect all Terran and Helios patrol groups, compare strength and supply, and commission new Terran patrol fleets from the Empire screen.
- **Anomaly events:** a tick-triggered event with two choices. Choice effects are queued as typed simulation commands.
- **AI systems:** the player-facing multi-worker advisor ranks colony targets, while the rival runs a separate deterministic decision loop with utility-scored strategic priorities, persistent policy / decision metadata and independent economy and research progression.
- **Campaign controls:** pause/resume, single-tick stepping, variable tick speed, save/load JSON, and a live canonical state checksum.

## Data and script examples

The Engine Lab loads its examples from actual files in this directory:

- `content/game.toml`: game manifest and enabled module list.
- `content/mods/stellar_base/`: base package manifest and economy definitions.
- `content/mods/stellar_balance/`: dependent balance package overriding the base economy definitions.
- `content/systems.toml`: TOML-defined event, command, economy and research schedule.
- `scripts/species_bootstrap.lua`: sandboxed Lua script returning typed entity commands.

The content probe parses the manifests, resolves the dependency order, mounts each package directory into the virtual filesystem, reports the winning override and fingerprints the effective content tree. The Lua probe loads the script file, evaluates it in an isolated bounded VM and submits its returned commands to a disposable simulation.

## Engine Lab

Open **Engine Lab** and press **Run all module probes**. These isolated checks call the actual v1 APIs; they do not mutate the active campaign.

| Probe | Real engine API demonstrated |
| --- | --- |
| Procedural galaxy | `moltke-map::generate_grid`, seeded terrain and deterministic graph generation |
| Raster region import | `moltke-map::import_region_map`, RGB palette, adjacency graph construction |
| Content packages | `GameManifest`, `ModManifest`, dependency resolution, `VirtualFileSystem` overlays and content fingerprinting |
| System schedule | TOML `SystemRegistry` validation and phase/dependency ordering |
| Lua mod command bridge | Isolated `LuaSandbox`, memory/instruction budgets and Lua-to-typed-command conversion |
| Rust runtime | `RuntimeHost`, registered `RuntimeSystem` handlers and deterministic per-system RNG |
| Replay verification | Core `Replay`, command recording, state checkpoints and deterministic rebuild |
| Logistics and combat | Trade-route delivery, battle resolution and diplomacy war-score updates |
| Lockstep coordination | Peer tick barrier and state-hash verification through `LockstepCoordinator` |

The main playable campaign also uses:

| Crate | Live campaign role |
| --- | --- |
| `moltke-core` | Authoritative world state, typed commands, ordered command queues, generic entities/components, calendar, save state and canonical checksums |
| `moltke-map` | Seeded graph generation used for the playable galaxy |
| `moltke-gameplay` | Economy, population, research, missions, diplomacy, science-ship movement, plus independent Engine Lab probes for logistics and combat |
| `moltke-events` | Event catalog, trigger evaluation, pending choice and command-based effects |
| `moltke-ai` | Parallel deterministic utility scoring for both the colony advisor and the autonomous Helios strategy planner |
| `moltke-presentation` | Renderer-neutral map snapshots and map-mode styling |
| `eframe / egui` | Native desktop UI, interactive galaxy, inspector and management screens |

## Architecture notes

The simulation is authoritative. UI controls submit typed commands for future ticks; the presentation reads world state and map snapshots. The campaign coordinator advances event evaluation, core commands and enabled gameplay modules through the fixed v1 campaign pipeline.

The sample uses integer/fixed-point authoritative values, ordered maps/sets, seeded randomness, fixed simulation ticks and canonical state checksums. The checksum is a replay/desynchronization diagnostic, not a cryptographic integrity guarantee.

Campaign persistence uses `Campaign::to_save_json` and `Campaign::from_save_json`. The generated galaxy seed is stored in a generic core entity component, so loading a campaign recreates the matching system names and system profiles.

The Engine Lab runs small isolated examples so the content, scripting, runtime, replay and lockstep components can be demonstrated without changing the state of the player's running campaign.

## Deliberate scope

This is a showcase vertical slice, not a finished commercial-scale 4X game. The rival AI is a focused vertical slice rather than a full grand-strategy opponent: it does not yet run a multi-front war planner, negotiate a broad treaty catalog, design custom ships, or use a large technology tree. The sample also has no production renderer, multiplayer socket transport, or finished mod browser. The lockstep crate is a coordination primitive; the host game still needs to provide authenticated network transport.

Lua scripting, content packages, the generic runtime host, replay verification, region-map import and lockstep coordination are demonstrated in the Engine Lab; they are not all wired into the main campaign tick loop.

## Suggested next steps

1. Load a full galaxy scenario from a TOML content package instead of the current generated sample.
2. Expand the rival planner with strategic wars, peace offers, multi-fleet orders and configurable personalities.
3. Add player fleet construction, logistics routes, tactical combat reports and a richer technology tree.
4. Add Lua-authored events and empire policies loaded from a mounted mod package.
5. Connect authenticated transport to the lockstep coordinator for an actual multiplayer host.

All game-specific names, scenario data and sample content in this directory are original.
