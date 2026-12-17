# Woodcutting

Chop the blocks listed below to gain Woodcutting XP. Any tool (or empty hand) works.

## XP Table

| Wood Type | Log | Stripped Log | Wood | Stripped Wood |
| --- | ---: | ---: | ---: | ---: |
| Oak | 70 | 70 | 70 | 70 |
| Spruce | 80 | 80 | 70 | 80 |
| Birch | 90 | 90 | 70 | 90 |
| Jungle | 100 | 100 | 70 | 100 |
| Acacia | 90 | 90 | 70 | 90 |
| Dark Oak | 90 | 90 | 70 | 90 |
| Cherry | 105 | 105 | 105 | 70 |
| Mangrove | 95 | 110 | 80 | 100 |
| Pale Oak | 130 | 130 | 110 | 90 |
| Crimson | 35 | 50 | 50 | 50 |
| Warped | 35 | 50 | 50 | 50 |

For Crimson and Warped, the four columns correspond to Stem, Stripped Stem, Hyphae, and Stripped Hyphae.

| XP | Other Blocks |
| ---: | --- |
| 80 | Mushroom Stem |
| 70 | Red Mushroom Block, Brown Mushroom Block |
| 10 | Mangrove Roots |

## Tree Feller

[Active ability](/guide/abilities). **Right-click air while holding an axe** to activate. While active, breaking any log of a tree with an axe fells all connected logs of the same wood type at once.

- Only works on natural trees: the logs must connect to matching natural leaves, or to the matching Wart Block / Shroomlight for Crimson and Warped huge fungi.
- Stripped logs do not trigger Tree Feller and are not felled with the tree.
- Fells up to 256 logs at once within a 12-block horizontal radius.
- Only the block you broke manually grants XP; the remaining felled logs still drop items normally.

Higher Woodcutting levels increase duration and shorten cooldown, entering Toggle Mode at level 47 — see [Active Abilities](/guide/abilities#duration).

## Configurable Options

| File | Option | Default | Description |
| --- | --- | --- | --- |
| `woodcutting_experience.toml` | `block_id = xp` | See [XP Table](#xp-table) | Unlisted or `0` blocks give no XP |
| `abilities.toml` | `[abilities.tree_feller]` | See [Active Abilities](/guide/abilities#configurable-options) | Cooldown and duration settings for Tree Feller |

A block ID cannot appear in more than one gathering skill's experience file; otherwise all gathering experience files are backed up and reset to defaults. Tree Feller's block limit and radius are not configurable.
