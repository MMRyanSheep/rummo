# Excavation

**Excavation** is a gathering [skill](/guide/skills) trained by digging soil, sand, gravel, clay, mud, snow, and similar sediment blocks with a shovel. Leveling Excavation unlocks rarer **Archaeology** treasures and improves the **Giga Drill Breaker** active ability.

## Active Ability: Giga Drill Breaker

Right-click air while holding any vanilla shovel (wooden, stone, copper, iron, golden, diamond, or netherite) to activate:

- Adds **+444** `MiningEfficiency` while active for near-instant digging of shovel-compatible blocks;
- Multiplies Excavation block break XP by **3x** by default (treasure bonus XP is unaffected);
- Multiplies Archaeology treasure drop chances by **3x** by default (capped at 100%).

Duration and cooldown follow the shared [Active Abilities](/guide/abilities) formula (`base_duration = 4.0` by default; enters Toggle Mode at Excavation Lv. 54).

## Passive Sub-Skill: Archaeology

Breaking natural Excavation blocks with a vanilla shovel gives each unlocked treasure in that block's pool an independent chance to drop alongside the block's normal drops, awarding bonus Excavation XP and an actionbar notice.

::: warning Upstream Pumpkin status
Archaeology treasure drops rely on `BlockDropItemEvent`, which is not yet finished in upstream Pumpkin. Until upstream completes it, treasures do not drop in-game yet.
:::

### Default Treasure Table

Configured in `excavation_treasures.toml` (levels scaled to Rummo's 1–100 progression):

| Unlock Lv. | Item | Base Chance | Bonus XP | Eligible Blocks |
| ---: | --- | ---: | ---: | --- |
| 1 | String | 5.00% | 20 | Dirt, Grass Block, Coarse Dirt, Rooted Dirt, Podzol, Mycelium, Mud, Muddy Mangrove Roots |
| 3 | Glowstone Dust | 5.00% | 80 | Dirt, Grass Block, Coarse Dirt, Rooted Dirt, Podzol, Mycelium, Sand, Red Sand, Mud, Muddy Mangrove Roots |
| 10 | Gunpowder | 5.00% | 30 | Gravel |
| 15 | Slimeball | 5.00% | 100 | Clay, Mud, Muddy Mangrove Roots |
| 18 | Bone | 5.00% | 30 | Gravel, Soul Sand, Soul Soil |
| 25 | Egg | 1.00% | 100 | Grass Block |
| 25 | Apple | 1.00% | 100 | Grass Block |
| 25 | Music Disc (13) | 0.05% | 3000 | Dirt, Grass Block, Coarse Dirt, Rooted Dirt, Podzol, Mycelium, Sand, Red Sand, Gravel, Clay, Mud, Muddy Mangrove Roots |
| 25 | Music Disc (Cat) | 0.05% | 3000 | Dirt, Grass Block, Coarse Dirt, Rooted Dirt, Podzol, Mycelium, Sand, Red Sand, Gravel, Clay, Mud, Muddy Mangrove Roots |
| 25 | Name Tag | 0.05% | 3000 | Dirt, Grass Block, Coarse Dirt, Rooted Dirt, Podzol, Mycelium, Sand, Red Sand, Gravel, Clay, Mud, Muddy Mangrove Roots |
| 35 | Cocoa Beans | 1.33% | 100 | Dirt, Coarse Dirt, Rooted Dirt, Podzol, Mud, Muddy Mangrove Roots |
| 35 | Diamond | 0.13% | 1000 | Dirt, Grass Block, Coarse Dirt, Rooted Dirt, Podzol, Mycelium, Sand, Red Sand, Gravel, Clay, Soul Sand, Soul Soil, Mud, Muddy Mangrove Roots |
| 50 | Red Mushroom | 0.50% | 80 | Dirt, Grass Block, Podzol, Mycelium |
| 50 | Brown Mushroom | 0.50% | 80 | Dirt, Grass Block, Podzol, Mycelium |
| 50 | Clock | 0.10% | 100 | Clay |
| 50 | Bucket | 0.10% | 100 | Clay |
| 75 | Cobweb | 0.50% | 150 | Clay |
| 75 | Cake | 0.05% | 3000 | Dirt, Grass Block, Coarse Dirt, Rooted Dirt, Podzol, Mycelium, Sand, Red Sand, Gravel, Clay, Mud, Muddy Mangrove Roots |
| 85 | Nether Quartz | 0.50% | 100 | Soul Sand, Soul Soil |
| 85 | Heart of the Sea | 0.02% | 5000 | Sand, Red Sand, Gravel, Clay |

## Experience Gain

Break any listed block while holding a vanilla shovel to earn Excavation XP. Blocks recently placed by players (15-minute in-memory cooldown) grant neither Excavation XP nor Archaeology treasures.

Per-block XP values are configured in `excavation_experience.toml`:

| XP | Blocks |
| ---: | --- |
| 90 | Muddy Mangrove Roots |
| 80 | Mud |
| 60 | Rooted Dirt |
| 40 | Clay, Coarse Dirt, Dirt, Grass Block, Gravel, Mycelium, Podzol, Red Sand, Sand, Snow Block, Soul Sand, Soul Soil |
| 20 | Snow (layer) |

## Configurable Options

| File | Option | Default | Description |
| --- | --- | --- | --- |
| `excavation_experience.toml` | `block_id = xp` | See [Experience Gain](#experience-gain) | Unlisted or `0` blocks give no XP; must not conflict with other gathering XP files |
| `excavation_treasures.toml` | `[giga_drill_breaker]` | `treasure_chance_multiplier = 3.0`, `xp_multiplier = 3.0` | Chance and block XP multipliers while Giga Drill Breaker is active (at least `1.0`) |
| `excavation_treasures.toml` | `[[treasures]]` | See [Default Treasure Table](#default-treasure-table) | Each entry defines `item`, `amount` (`1..=64`), `level` (`>= 1`), `chance` (`0.0..=1.0`), `xp`, and `blocks` |
| `abilities.toml` | `[abilities.giga_drill_breaker]` | See [Active Abilities](/guide/abilities#configurable-options) | Cooldown and duration settings for Giga Drill Breaker |
