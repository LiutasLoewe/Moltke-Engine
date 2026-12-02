# Stellar Dominion — Moltke Engine Example

An original space grand-strategy / 4X game example built on the Moltke Engine v1 API.

This example is inspired by the broad genre and gameplay loop of games such as Stellaris. It is not a copy of Stellaris, does not use Paradox assets or data, and does not load Stellaris saves or mods. All names, lore, maps, and future game content should be original.

## Engine baseline

This example targets the `main.v1` engine line (Rust 1.88+, edition 2024). It deliberately lives under `examples/` and does not change workspace crates or engine APIs.

The v1 engine already provides useful foundations:

- deterministic ticks, seeded randomness, commands, saves, and replay checksums
- graph-based maps and pathfinding
- countries, provinces, ownership, and stability
- event choices and scripted effects
- optional economy, population, diplomacy, and military-movement modules
- renderer-neutral map snapshots and the existing egui desktop shell

## Game concept

**Stellar Dominion** is a single-player, pausable space empire simulator. The galaxy is represented as a graph:

| Space-game concept | Moltke v1 starting point |
| --- | --- |
| Star system | Map node / province |
| Hyperlane | Directed map edge |
| Empire | Country |
| System control | Province owner |
| Galaxy map | Map render snapshot |
| Game day | Simulation tick / configured calendar |
| Random anomaly | Event runtime and seeded random stream |

## Intended playable vertical slice

The first playable milestone should focus on a small, complete loop rather than attempting to reproduce every feature of a large commercial 4X game:

1. Generate or load a small galaxy with named star systems and hyperlanes.
2. Select an empire and inspect its systems.
3. Explore an unclaimed neighboring system.
4. Spend resources to establish a colony and claim the system.
5. Produce basic energy, minerals, and research each game cycle.
6. Research one of a few technologies and unlock a simple bonus.
7. Move a fleet along hyperlanes and resolve a lightweight encounter.
8. Present occasional anomalies as event choices.
9. Save and reload the campaign deterministically.

## Suggested follow-up milestones

- **MVP:** galaxy map, empire ownership, exploration, colonization, basic resources, research, save/load.
- **Strategy:** diplomacy, trade, factions, policies, population growth, and more event chains.
- **Military:** fleets, ship designs, movement orders, combat resolution, and strategic objectives.
- **Presentation:** star-system detail panel, resource bar, research and diplomacy screens, map overlays, and tooltips.
- **Late game:** crises, federations, megastructures, and procedural galaxy scenarios.

## Running the current engine shell

From the repository root:

```sh
cargo run -p moltke-app
```

The current desktop shell is a generic map/scenario editor and simulation demonstrator. It is **not yet the finished Stellar Dominion game**: its built-in demo scenario is still the engine's generic frontier map. Use the editor to explore the existing map, ownership, tick, and scenario-save facilities.

## Implementation notes

Keep authoritative gameplay state deterministic: use integer or fixed-point quantities, stable ordered collections, seeded randomness, and typed commands. Treat rendering as a view of simulation state. Do not let UI frame timing directly change authoritative game outcomes.

Before adding game-specific systems, inspect the v1 APIs in `moltke-core`, `moltke-gameplay`, `moltke-events`, `moltke-map`, and `moltke-presentation`. Prefer composing existing modules over changing engine contracts for this example.

## Status

This folder documents the game concept and a staged implementation plan. It does not claim that the full feature list above is implemented yet.
