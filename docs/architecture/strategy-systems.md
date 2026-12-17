# Genre-agnostic strategy systems

Names such as country, province, army, corporation, or population belong to game content. The core supplies stable IDs, directed graph nodes/edges, integer and fixed-point values, typed commands, and read-only snapshots.

## Crate boundaries

- `moltke-core`: ticks, commands, graph, modifiers, triggers, event save state, saves, replays, and state hashes. It does not depend on a renderer, Lua VM, image decoder, or network stack.
- `moltke-content`: TOML parsing, game/mod manifests, deterministic dependency order, layered VFS, override reports, localization lookup, and ordered simulation-system schedules.
- `moltke-runtime`: binds system IDs to compiled Rust handlers, derives per-system deterministic random streams, and applies planned command batches at tick boundaries.
- `moltke-modding`: constrained Lua 5.4 chunks that read snapshots and return typed core commands.
- `moltke-events`: event definitions, trigger evaluation, cooldown/once policy, player options, and effect scheduling.
- `moltke-map`: PNG/BMP RGB region and grayscale heightmap import, adjacency graph construction, and seeded grid generation.
- `moltke-gameplay`: optional diplomacy, economy/production, population needs, military movement, and campaign save bundling.
- `moltke-ai`: parallel utility scoring over immutable candidates and deterministic result ordering.
- `moltke-app`: optional native egui shell and authoring tool; it consumes renderer snapshots and keeps scenario editing outside authoritative core state until tick commands are submitted.
- `moltke-net`: transport-independent lockstep tick barrier, peer command identity checks, and state-hash divergence reporting. It does not implement transport, peer authentication, rollback, or desync recovery.

The app crate supplies an interactive egui map, tick controls, province/country inspector, and JSON scenario editing. `moltke-renderer` separately encodes positioned graph nodes and links with `wgpu`; province polygons, desktop-app integration, camera/culling, and an observer/headless app remain future work. The runtime API handles generic core systems; adapters for current event and gameplay modules remain to be added.

## Maps and pathfinding

`MapGraph` is a directed graph. Nodes have stable IDs, keys, optional integer 3D positions, and tags. Edges have stable IDs, endpoints, tags, and positive integer base costs. Use two directed edges for a bidirectional route. Land regions and star systems use the same representation.

`moltke-map` reads PNG/BMP RGB rasters; each non-background color maps to a node definition. The importer computes integer centroids, optional mean height, and four-neighbor directed adjacency. A seeded grid generator provides a simple reproducible procedural map. General-purpose procedural world generation and a visual map editor remain future work.

Core supports Dijkstra and A*. Movement-cost overrides are computed before path search; `None` blocks an edge. A* receives caller-supplied admissible integer lower bounds and requires zero at the goal. The pathfinder never invokes Lua.

## Entities, modifiers, and gameplay

`EntityId` identifies generic actors. `StatId` names data-defined values such as `tax_income`, `fleet_capacity`, or `mana_regen`. Fixed-point values use scale 10,000. Additive values are summed before multiplicative factors, which apply in modifier-ID order; expiry and derived per-tick caching are supported.

`moltke-gameplay` includes directional relations, treaties, wars and bounded warscore; peace offers; owner/resource stockpiles, input/output production rules, population needs, and deterministic ideology shares; trade routes with shared per-edge capacities; plus unit stacks with path orders and per-edge supply consumption, and battle resolution tied to warscore. Government, cores, buildings, supply-flow distribution, and complete population growth/ideology behavior remain future work.

## Events, Lua, and saves

Core trigger expressions cover tick thresholds, fixed-point stat comparisons, and all/any/not composition. TOML event catalogs define triggers and options. The host evaluates regular events at tick boundaries and can explicitly dispatch named on-action hooks; opening an event and resolving a choice are scheduled commands, so pending choices and cooldowns are saved and replayable. Mean-time-to-happen is seeded and deterministic. Decision catalogs and complete mission/research trees remain future work; current mission and technology APIs track simple progress and prerequisites.

Lua scripts run in fresh VMs with memory/instruction limits, no implicit random functions, and a read-only tick/country/province snapshot. They return a bounded array of typed commands. Host code remains responsible for scheduling and handling command outcomes.

Simulation saves use versioned JSON. Version 6 includes generic entity/component state and reads versions 3 through 5 with defaults for fields introduced later. `Campaign` wraps the core save with optional gameplay state. Replays store a starting save, canonical ordered commands, and optional checksums. The FNV-1a-64 state checksum is for divergence diagnostics, not security.

## Determinism boundary and remaining work

The host controls wall-clock pacing; only integer ticks enter simulation. Commands are ordered by tick/player/sequence. Worker calculations read immutable input and sort results before commands are queued. Rendering, caches, locale resolution, and wall-clock speed remain outside authoritative state.

Multiplayer transport is after 1.0. Before any lockstep claim, Moltke still needs deterministic full-tick orchestration across gameplay modules, cross-build replay checks, a pinned compatibility contract, and desync diagnostics. The VFS content fingerprint is non-cryptographic and does not establish trust in a mod publisher.

`moltke-net` currently provides only the deterministic coordination primitive: every configured peer submits one bounded command batch per next tick, and the coordinator advances after all batches arrive. Its state hashes are divergence diagnostics, not authentication. There is no wire protocol, transport, rollback, prediction, reconnect, or malicious-peer protection; the crate is not yet a production multiplayer implementation.

The TOML map snippets in earlier design notes are schema sketches; no general node/edge TOML loader exists yet. Current map import consumes RGB/heightmap image files and an in-memory palette.
