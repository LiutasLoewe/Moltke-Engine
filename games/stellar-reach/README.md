# Stellar Reach

Stellar Reach is an original science-fiction grand-strategy game built on the Moltke Engine.

The game is a separate Cargo package in the Moltke workspace. It reuses Moltke's deterministic simulation, event, and gameplay foundations while keeping game-specific rules, content, and presentation inside this directory.

## Current development state

The first milestone establishes a runnable desktop application and a small campaign session backed by Moltke's `Campaign` simulation. The current UI can create a seeded new campaign and advance the simulation by one tick.

Galaxy generation, empires, species, planets, economy content, research trees, fleets, and diplomacy UI are planned follow-up milestones. They are not represented as implemented features yet.

## Build and run

From the repository root:

```sh
cargo run -p stellar-reach
```

Run the game package tests:

```sh
cargo test -p stellar-reach
```
