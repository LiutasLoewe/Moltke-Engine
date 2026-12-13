# Stellar Reach

Stellar Reach is an original science-fiction grand-strategy game built on the Moltke Engine.

The game is a separate Cargo package in the Moltke workspace. It reuses Moltke's deterministic simulation, event, graph, and gameplay foundations while keeping game-specific rules, content, and presentation inside this directory.

## Current development state

The desktop application starts a seeded campaign backed by Moltke's `Campaign` simulation. The first galaxy milestone is implemented:

- 80 procedurally generated star systems by default.
- Deterministic system positions, star classes, and planetary bodies from the campaign seed.
- One to six generated planets per star system, with basic planet types and habitability.
- A connected, bidirectional hyperlane network represented by Moltke's `MapGraph`.
- A galaxy map that renders stars and hyperlanes and shows system details on hover.
- Campaign tick controls and a seed field for generating another galaxy.

The galaxy generator accepts 8 to 512 systems and has tests for deterministic generation, distinct seeds, graph connectivity, and valid planet identifiers.

Empires, species gameplay, colonization, detailed planetary population, economy content, research trees, ship design, full diplomacy, and campaign AI remain planned work.

## Build and run

From the repository root:

```sh
cargo run -p stellar-reach
```

Run the game package tests:

```sh
cargo test -p stellar-reach
```

Build only the desktop game:

```sh
cargo build -p stellar-reach
```
