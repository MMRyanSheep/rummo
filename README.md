<div align="center">

# Rummo

[![Wiki](https://github.com/MMRyanSheep/rummo/actions/workflows/wiki.yml/badge.svg)](https://github.com/MMRyanSheep/rummo/actions/workflows/wiki.yml)
[![Pumpkin Plugin](https://img.shields.io/badge/Pumpkin-Plugin-orange.svg)](https://github.com/Pumpkin-MC/Pumpkin)
[![Target: wasm32-wasip3](https://img.shields.io/badge/Target-wasm32--wasip3-654FF0.svg)](https://webassembly.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

[Wiki](https://mmryansheep.github.io/rummo/) • [Releases](https://github.com/MMRyanSheep/rummo/releases) • [Issues](https://github.com/MMRyanSheep/rummo/issues) • [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin)

</div>

[Rummo](https://github.com/MMRyanSheep/rummo) is an MMO-style skills and abilities plugin built in Rust for the [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin) Minecraft server. Compiled as a WebAssembly component (`wasm32-wasip3`), it brings skill progression, passive bonuses, timed active abilities, and persistent player data to Pumpkin servers.

> [!IMPORTANT]
> Rummo is currently under active development.
>
> Targets Pumpkin's WebAssembly plugin runtime (`pumpkin-plugin-api` `0.3.0+26.4-26.70`).

## Quick Start

Build the plugin from source (`rust-toolchain.toml` pins Rust `1.100.0` with the `wasm32-wasip3` target):

```sh
cargo build-plugin --release
```

Copy `target/wasm32-wasip3/release/rummo.wasm` into your Pumpkin server's `plugins/` directory and start the server. Default TOML configuration files are generated automatically in the plugin's data folder on first load.

For local development, place a Pumpkin executable in `server/` (such as `pumpkin-ARM64-macOS`, `pumpkin-X64-macOS`, `pumpkin-macos`, or `pumpkin` on macOS; `pumpkin-X64-Windows.exe`, `pumpkin-ARM64-Windows.exe`, `pumpkin-windows.exe`, or `pumpkin.exe` on Windows; or `pumpkin-X64-Linux` / `pumpkin-ARM64-Linux` / `pumpkin` on Linux) or set `PUMPKIN_EXE`, then build, install, and launch the server in one step:

```sh
cargo run
```

On macOS/Linux, `cargo run` automatically marks a downloaded Pumpkin binary executable if its execute bit is missing. If macOS Gatekeeper blocks a browser-downloaded binary, allow it in **System Settings -> Privacy & Security** or run `xattr -d com.apple.quarantine server/pumpkin-ARM64-macOS`.

See the [Wiki](https://mmryansheep.github.io/rummo/) for gameplay guides, skill details, commands, and configuration options.

## Goals

- **Performance**: Native Rust compiled to WebAssembly (`wasm32-wasip3`), backed by an in-memory progress cache and periodic persistence flushes.
- **Gameplay Depth**: Classic MMO-style skill progression, passive effects, and active abilities designed to fit vanilla Minecraft survival.
- **Configurability**: Tune experience curves, skill effects, ability cooldowns and durations, boss bar styling, and translations through TOML files.
- **Localization**: Automatic per-player client language selection with bundled `en_us` and `zh_cn` translations and extensible `lang/*.toml` files.
- **Reliability**: Embedded `redb` storage (`skills.redb`) with batched autosaves every minute, a durable sync about every five minutes, and a final flush on plugin unload.

## Features

Core systems (TOML configuration, embedded `redb` persistence, Boss Bar UI, `en_us`/`zh_cn` localization, staff commands) and 7 foundational skills (**Mining** + Super Breaker, **Woodcutting** + Tree Feller, **Axes**, **Swords**, **Unarmed** + Berserk/Block Cracker, **Acrobatics**, and **Forging**) are already implemented. The checklist below tracks the **before 0.1 release** roadmap:

- Core & Progression
  - [x] **Per-Skill Status Panels (`/<skill>`)**: Classic mcMMO-style chat panels with hover tooltips, live stats, and permission nodes
  - [ ] **Exponential Levelling Curve**: Replace the linear XP formula with `multiplier × level^exponent + base`
- Combat Skills
  - [x] **Maces XP Gain**: Combat experience scaled by mace damage and target type
  - [ ] **Maces Passives**: Cripple (Slowness) and Crush (level-scaled flat bonus damage)
  - [ ] **Archery**: Charge-scaled bow XP with Skill Shot, Daze, and Arrow Retrieval passives
  - [ ] **Crossbows**: Distance-scaled bolt XP with Powered Shot and Trick Shot ricochet passives
  - [ ] **Tridents**: Melee and thrown XP with Impale (charge-scaled melee and flat thrown bonus damage)
  - [ ] **Spears**: Melee XP with Spear Mastery (damage and PvP scaling) and on-hit Speed boost
  - [ ] **Taming**: Taming and pet-combat XP, pet passives (Gore bleed, Fast Food healing, environmental damage reduction), and Call of the Wild summoning
  - [ ] **Combat Limit Break Abilities**: High-tier burst abilities and cooldowns for Maces, Archery, Crossbows (armor penetration), Tridents (with Riptide synergy), and Spears
- Gathering Skills
  - [ ] **Excavation**: Shovel digging XP and Archaeology / Treasure Hunt hidden loot drops
  - [x] **Herbalism XP Gain**: Experience from harvesting crops and plant blocks
  - [ ] **Herbalism Passives**: Green Thumb, Double Drops, Farmer's Diet, and Hylian Luck
  - [ ] **Fishing**: Catch XP, Treasure Hunter, Magic Hunter, Fisherman's Diet, Shake, and Ice Fishing
  - [ ] **Gathering Active Abilities**: Giga Drill Breaker (Excavation rapid digging and bonus drops) and Green Terra (Herbalism triple drops and block conversion)
- Utility & Child Skills
  - [ ] **Alchemy**: Brewing XP, Catalysis level-scaled brewing speedup, and Concoctions custom potion recipes with tiered unlocks
  - [ ] **Salvage**: Scrap Collector (durability-scaled material recovery) and Arcane Salvage (enchantment extraction into enchanted books with interactive UI)
  - [ ] **Smelting**: Understanding the Art (XP bonus), Fuel Efficiency, and Second Smelt (double furnace output)
  - [ ] **Child Skill Derivation**: Dynamic level calculation for derived skills — Salvage (`Forging + Fishing`) and Smelting (`Mining + Forging`)
  - [ ] **New Skill Commands, Permissions & Configs**: `/<skill>` panels, permission nodes, and TOML configs (drop, loot, recipe, and salvage tables) across all 12 planned skills

## Contributions

Contributions are welcome! Feel free to open an [issue](https://github.com/MMRyanSheep/rummo/issues) or submit a pull request. Before opening a PR, please make sure the following checks pass:

```sh
cargo fmt --all
cargo clippy -p rummo --target wasm32-wasip3
cargo test -p rummo
cargo build-plugin
```

## License

Rummo is licensed under the [MIT License](LICENSE).
