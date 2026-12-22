# Modding and scripting

Moltke uses both structured content and Lua 5.4. TOML defines package manifests, game data, event definitions, and UI layouts. Lua supplies behavior. Rust remains the trusted engine and host API.

## Package loading

`moltke-content` validates IDs and manifest structure, resolves transitive dependencies in deterministic topological order, and mounts packages into a virtual filesystem. Requested mod order breaks ties; later packages override earlier files. Every override records both source IDs. Directory loading is sorted and rejects symbolic links. Content paths are ASCII, slash-separated, and reject traversal segments.

Localization is key-based. Later package values override earlier ones; resolution checks the requested locale, then the game fallback locale, then returns the key so missing translations remain visible.

The mounted virtual filesystem exposes a deterministic content fingerprint over effective normalized paths, winning source IDs, and file bytes. This is suitable for replay/content compatibility checks, not for verifying publisher identity or malicious changes.

During development, `VirtualFileSystem::replace_mount` and
`replace_mount_directory` atomically replace a package layer while preserving
its load precedence. Removed override files reveal the lower layer again;
invalid replacements leave the old mount intact. The host must rebuild and
validate parsed catalogs before switching a running game to them, so this is a
safe VFS reload primitive rather than automatic full-game hot reload.

## Deterministic system schedules

`SystemRegistry` loads `systems.toml`, validates system identifiers and dependencies, and resolves a stable order across the fixed `input`, `events`, `commands`, `gameplay`, and `cleanup` phases. Dependencies within one phase are topologically sorted with system IDs as tie-breakers; cross-phase dependencies may only point forward. Explicit enablement replaces the file's defaults. The registry defines order only; the host still binds registered IDs to trusted Rust system implementations. See `examples/game/systems.toml`.

## Lua simulation API

`LuaSandbox::execute_commands` creates a fresh VM, installs a read-only `snapshot` table containing the current tick, countries, provinces, and ordered generic entities, and evaluates a chunk that returns an array of command tables. The host converts only supported command kinds to `CommandAction` values and assigns the target tick and deterministic sequence numbers. Callers schedule the returned vector atomically with `Simulation::schedule_commands`.

Example:

```lua
return {
  {
    kind = "set_country_stability",
    country_id = 1,
    stability_bp = 6500
  },
  {
    kind = "add_modifier",
    modifier_id = 42,
    target_entity_id = 1,
    stat = "tax_income",
    modifier_kind = "multiplicative",
    value_raw = 11000,
    source = "event.frontier_market",
    expires_at_tick = 120
  }
}
```

Supported command kinds include `add_country`, `add_province`, `transfer_province`, `set_country_stability`, `set_stat`, `add_modifier`, `create_entity`, entity tag changes, and typed component-field updates. Component values are integers, fixed-point values, booleans, text, or references to existing entities. Unknown kinds, invalid identifiers, invalid numeric values, overlong result arrays, memory exhaustion, and instruction-budget exhaustion fail before commands are returned.

`examples/scripts/generic_entities.lua` shows how a game can create a tagged actor and attach genre-specific identity and government fields without adding engine code.

## Events

`moltke-events` parses TOML event catalogs. Trigger expressions use the core `TriggerExpr` schema; event definitions provide a recipient, options, localization keys, once/cooldown policy, and command effects. An optional `mean_time_to_happen_ticks = N` applies a deterministic seeded 1/N hazard on each eligible tick after the trigger is true. The host evaluates catalog entries in sorted event-ID order, so the random stream remains stable. Opening an event and resolving a player choice are scheduled core commands, so pending choices, cooldowns, and once-only status survive saves and replay.

Example trigger encoding:

```toml
[[events]]
id = "frontier_market"
recipient = 1
once = true
trigger = { op = "stat_compare", args = { entity = 10, stat = "stability", comparison = "less", value = 2500 } }

[[events.options]]
id = "charter"
localization_key = "event.frontier_market.charter"
effects = [{ SetCountryStability = { country_id = 1, stability_bp = 6500 } }]
```

An event can also subscribe to a named hook instead of being checked during
every regular tick evaluation:

```toml
[[events]]
id = "border_incident"
recipient = 1
on_action = "province.transferred"
once = true
trigger = { op = "always" }
```

The host dispatches it at the point that matches its game rules with
`EventEngine::dispatch_on_action(simulation, catalog, "province.transferred")`.
Only definitions with that exact hook name are evaluated. Hook names are
lowercase ASCII IDs; hooks are opt-in and are not emitted automatically by the
engine. Hook-bound event definitions are excluded from regular tick checks.

Event effects are queued in option order and share the same target tick. Failures appear in command outcomes; scripts cannot mutate the world directly.

## Decisions

Decisions are player-invoked actions with a trigger, a recipient, and an ordered effect list. `DecisionCatalog::from_toml` loads them from a `[[decisions]]` file. `DecisionEngine::is_available` checks the trigger, player, once-only use, and cooldown; `DecisionEngine::execute` queues all effects for the next tick as one command batch.

```toml
[[decisions]]
id = "grant_city_charter"
recipient = 1
localization_key = "decision.grant_city_charter"
trigger = { op = "stat_compare", args = { entity = 1, stat = "stability", comparison = "greater_or_equal", value = 5000 } }
once = true
effects = [{ SetCountryStability = { country_id = 1, stability_bp = 6500 } }]
```

`DecisionHistory` stores per-player use ticks and supports serde serialization. `Campaign` includes it in campaign saves and exposes availability and execution methods. Hosts that manage saves outside `Campaign` should persist the history with their game state; it is separate from the core event runtime because decisions are owned by the game layer.

## Safety and determinism

- Lua uses `mlua` with Lua 5.4, a memory cap, and an instruction budget. Only the `table`, `string`, `math`, and `utf8` libraries are loaded. `os`, `io`, `package`/`require`, `debug`, `coroutine`, `load`, `loadfile`, `dofile`, `collectgarbage`, `string.dump`, and `math.random`/`math.randomseed` do not exist, and precompiled bytecode is rejected.
- `pairs` and `next` visit keys in a fixed order: numbers, then strings, then booleans, each ascending. Stock Lua uses a different order on every run. Tables with other key types (tables, functions) raise an error when iterated. `table.sort` is stable.
- `tostring` and `string.format` return the type name for tables and functions instead of a memory address.
- Running out of instructions ends the script. `pcall` and `xpcall` cannot catch it. `__gc` metamethods are not available, because Lua runs finalizers without instruction checks.
- `xpcall` runs its handler after the failed call has returned.
- Known limits: one call into a built-in function counts as a single instruction, so a costly `string.find` pattern on a very long string is bounded only by the memory cap. Floating-point functions such as `math.sin` can differ between platforms; use integers or `value_raw` for simulation values.
- Simulation script chunks use isolated VMs; persistent Lua globals cannot leak across runs.
- Filesystem, process, operating-system, network, debug, and native-module access are not available to scripts.
- Host code must validate every command and must not expose mutable core references.
- The current Lua snapshot is intentionally small. Mod-controlled AI, UI extensions, automatic game-specific hook emission, hot reload, and multiplayer script compatibility are still unimplemented.
