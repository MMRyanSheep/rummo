# Mining

**Mining** is a [skill](/guide/skills) that rewards breaking stone and ore blocks with a pickaxe. It increases bonus drops from mining, increasing mining effciency and is unique in having two Super Abilities, Super Breaker for mining and Blast Mining for TNT.

## Experience Gain

Experience is earned by breaking blocks with a pickaxe. Per-block XP values are configured in `mining_experience.toml`. The default values are listed below.

### Ores

| Block | XP |
| ------- | ---: |
| Ancient Debris | 7777 |
| Deepslate Diamond Ore | 3600 |
| Diamond Ore | 2400 |
| Deepslate Copper Ore | 1900 |
| Deepslate Gold Ore | 1900 |
| Deepslate Emerald Ore | 1700 |
| Copper Ore | 1400 |
| Deepslate Lapis Ore | 1400 |
| Deepslate Iron Ore | 1300 |
| Gold Ore | 1300 |
| Nether Gold Ore | 1300 |
| Emerald Ore | 1000 |
| Iron Ore | 900 |
| Deepslate Redstone Ore | 900 |
| Lapis Lazuli Ore | 800 |
| Deepslate Coal Ore | 700 |
| Redstone Ore | 600 |
| Coal Ore | 400 |
| Nether Quartz Ore | 300 |
| Gilded Blackstone | 200 |

### Stone & terrain

| Block | XP |
| ------- | ---: |
| Reinforced Deepslate | 500 |
| Smooth Basalt | 300 |
| Obsidian | 150 |
| Blackstone | 55 |
| Basalt | 40 |
| Mud Bricks | 40 |
| Dripstone Block | 35 |
| Deepslate | 30 |
| Magma Block | 30 |
| Mossy Cobblestone | 30 |
| Packed Mud | 30 |
| Sandstone | 30 |
| Terracotta | 30 |
| Andesite | 15 |
| Blue Ice | 15 |
| Cobbled Deepslate | 15 |
| Diorite | 15 |
| End Stone | 15 |
| Glowstone | 15 |
| Granite | 15 |
| Netherrack | 15 |
| Packed Ice | 15 |
| Stone | 15 |
| Tuff | 10 |
| Crimson Nylium | 5 |
| Warped Nylium | 5 |

### Decorative & polished blocks

| Block | XP |
| ------- | ---: |
| Crying Obsidian | 3000 |
| Purpur Pillar | 250 |
| Purpur Stairs | 250 |
| Purpur Block | 200 |
| Purpur Slab | 150 |
| Red Sandstone | 100 |
| Chain | 100 |
| Prismarine / Prismarine Bricks / Dark Prismarine | 70 |
| Sea Lantern | 70 |
| Nether Bricks (all variants) | 50 |
| Stone Bricks (all variants) | 50 |
| End Bricks | 50 |
| Coloured Terracotta (all 16 colours) | 50 |

### Amethyst

| Block | XP |
| ------- | ---: |
| Amethyst Block | 500 |
| Budding Amethyst | 400 |
| Amethyst Cluster | 60 |
| Large Amethyst Bud | 30 |
| Medium Amethyst Bud | 20 |
| Small Amethyst Bud | 10 |

### Sculk

| Block | XP |
| ------- | ---: |
| Sculk Shrieker | 12 |
| Sculk Catalyst | 10 |
| Sculk Sensor | 6 |
| Sculk | 4 |
| Sculk Vein | 3 |

### Coral blocks (broken with a pickaxe)

| Block | XP |
| ------- | ---: |
| Horn Coral Block | 125 |
| Fire Coral Block | 90 |
| Brain Coral Block | 80 |
| Tube Coral Block | 75 |
| Bubble Coral Block | 70 |

## Mining Efficiency

When using a suitable tool, each Mining level adds 0.1 mining efficiency (applying to the same attribute as the Efficiency enchantment). For example, level 50 grants +5 efficiency.

## Double & Triple Drops

Mining **ores** has a chance to yield double or triple drops. See the [Ores](/skills/mining-experience#ores) section of the XP table for eligible blocks.

| Mining Level | Normal Drop | Double | Triple |
| ---: | ---: | ---: | ---: |
| 1 | 96% | 3% | 1% |
| 10 | 60% | 30% | 10% |
| 25 | 0% | 75% | 25% |
| 50 | 0% | 50% | 50% |
| 100+ | 0% | 0% | 100% |

Each level adds +1% triple-drop chance and +3% double-drop chance; triple drops take priority.

## Super Breaker

[Active ability](/guide/abilities). **Right-click air while holding a pickaxe** to massively boost mining efficiency (+444) while active.

Any vanilla pickaxe works: wooden, stone, copper, iron, golden, diamond, or netherite. Higher Mining levels increase duration and shorten cooldown, entering Toggle Mode at level 54 — see [Active Abilities](/guide/abilities#duration).

## Configurable Options

| File | Option | Default | Description |
| --- | --- | --- | --- |
| `mining.toml` | `speed_bonus_per_level` | `0.1` | Mining efficiency added per level; non-negative, `0` disables |
| `mining_experience.toml` | `block_id = xp` | See [XP Table](/skills/mining-experience) | Unlisted or `0` blocks give no XP |
| `abilities.toml` | `[abilities.super_breaker]` | See [Active Abilities](/guide/abilities#configurable-options) | Cooldown and duration settings for Super Breaker |

Multiplied drop chances and Super Breaker's efficiency bonus are not configurable.
