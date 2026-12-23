# Herbalism

Harvest plants and mature crops to gain Herbalism XP. Leveling Herbalism increases extra drop chances, unlocks automatic crop replanting and block conversions, and extends the **Green Terra** active ability.

## Active Ability: Green Terra

Right-click air while holding any vanilla hoe (including Copper Hoe) to activate:

- Harvesting Herbalism plants and mature crops (including right-click harvesting Sweet Berry Bushes) has a **100%** chance by default to yield **triple drops** (works with any tool);
- **Green Thumb** block conversions are guaranteed (**100%** success rate) while active.

Duration and cooldown follow the shared [Active Abilities](/guide/abilities) formula (`base_duration = 5.0` by default; enters Toggle Mode at Herbalism Lv. 47).

## Passive & Utility Sub-Skills

### Double Drops

Available from Lv. 1. Breaking blocks in the Herbalism XP table (the 7 ageable crops must be mature; container items such as Bee Nests are excluded) or right-click harvesting a mature Sweet Berry Bush has a chance to yield **double drops**:

- Scales linearly at `+1%` per level, reaching **100%** at Lv. 100.
- Upgraded to triple drops while **Green Terra** is active.

### Green Thumb

Available from Lv. 1 with two effects:

- **Crop Replanting**: Breaking a mature Wheat, Carrots, Potatoes, Beetroots, Nether Wart, or Cocoa crop has a chance (up to **100%** at Lv. 100) to automatically replant it at `age = 0` (preserving Cocoa facing). Consumes 1 matching seed/crop from the block's drops first, falling back to the player's inventory or off-hand.
- **Block Conversion**: Right-click the following blocks directly with **Wheat Seeds**, consuming 1 seed (free in Creative), for a level-scaled chance (up to **100%** at Lv. 100; always **100%** during **Green Terra**) to convert them:
  - Dirt → Grass Block
  - Cobblestone → Mossy Cobblestone
  - Stone Bricks → Mossy Stone Bricks
  - Cobblestone Wall → Mossy Cobblestone Wall (preserves connections & waterlogged state)
  - Stone Brick Wall → Mossy Stone Brick Wall (preserves connections & waterlogged state)

### Shroom Thumb

Unlocks at Herbalism **Lv. 15**. While carrying at least one **Red Mushroom** and one **Brown Mushroom**, **sneak-right-click** Dirt, Grass Block, Coarse Dirt, or Rooted Dirt with either mushroom to consume one of each (free in Creative, cancels normal mushroom placement) for a chance to turn it into **Mycelium**:

- `7.5%` at Lv. 15, scaling linearly to **50%** at Lv. 100.

### Hylian Luck

Unlocks at Herbalism **Lv. 10**. Breaking matching blocks with any vanilla **sword** gives a chance (`1%` at Lv. 10, scaling linearly to **10%** at Lv. 100) to drop a bonus treasure item:

| Group | Default | Matching Blocks | Default Drops |
| --- | --- | --- | --- |
| `bushes` | Enabled | Short/Tall Grass, Ferns, Dead Bush, Dry Grass, Bush, all vanilla Saplings & Mangrove Propagule | Melon Seeds, Pumpkin Seeds, Cocoa Beans |
| `flowers` | Enabled | All vanilla single/tall flowers, Pink Petals, Wildflowers | Potato, Carrot, Apple |
| `pots` | Disabled | Flower Pot and all potted variants (`potted_*`) | Diamond, Emerald, Gold Nugget |

> The `pots` group is disabled by default until general placed-block tracking is added to prevent farming rare gems; server admins can enable or customize all three drop tables in `herbalism.toml`.

## XP Gain

Break any of the plant or crop blocks listed below to earn Herbalism XP. Any tool (or empty hand) works.

Certain crops must reach a minimum growth stage (`age`) before awarding XP:

| Crop | Required Age | Notes |
| --- | --- | --- |
| Wheat, Carrots, Potatoes | `age >= 7` | Must be fully mature |
| Beetroots, Nether Wart | `age >= 3` | Must be fully mature |
| Cocoa, Sweet Berry Bush | `age >= 2` | Cocoa must be fully mature; Sweet Berry Bush counts once bearing berries (age 2 or 3) |

All other Herbalism blocks (Torchflower, Sugar Cane, Cactus, flowers, grass, mushrooms, coral, kelp, etc.) have no age requirement. Default XP values are listed below:

### Crops

| XP | Blocks |
| ---: | --- |
| 90 | Torchflower |
| 50 | Beetroots, Carrots, Nether Wart, Potatoes, Sweet Berry Bush, Wheat |
| 30 | Cocoa, Sugar Cane |
| 20 | Melon, Pumpkin |

### Flowers & Tall Plants

| XP | Blocks |
| ---: | --- |
| 500 | Wither Rose |
| 300 | Allium |
| 150 | Azure Bluet, Blue Orchid, Cornflower, Golden Dandelion, Lily of the Valley, Orange Tulip, Oxeye Daisy, Pink Tulip, Red Tulip, White Tulip |
| 100 | Dandelion, Poppy |
| 66 | Open Eyeblossom, Closed Eyeblossom |
| 60 | Cactus Flower |
| 50 | Lilac, Peony, Rose Bush, Sunflower, Large Fern, Tall Grass |
| 30 | Cactus, Dead Bush |
| 15 | Firefly Bush, Wildflowers |
| 11 | Bush |
| 10 | Pink Petals |

### Grass, Ferns, Vines & Ground Cover

| XP | Blocks |
| ---: | --- |
| 12 | Tall Dry Grass |
| 10 | Fern, Short Grass, Vine, Bamboo, Weeping Vines Plant, Twisting Vines Plant |
| 6 | Short Dry Grass |
| 2 | Leaf Litter |
| 1 | Glow Lichen |

### Cave & Lush Plants

| XP | Blocks |
| ---: | --- |
| 160 | Pitcher Plant |
| 150 | Moss Block, Pale Hanging Moss |
| 140 | Big Dripleaf, Small Dripleaf |
| 90 | Cave Vines, Cave Vines Plant |
| 10 | Pale Moss Block, Pale Moss Carpet |

### Mushrooms & Fungi

| XP | Blocks |
| ---: | --- |
| 150 | Brown Mushroom, Red Mushroom |
| 50 | Crimson Fungus, Warped Fungus |

### Nether Vegetation

| XP | Blocks |
| ---: | --- |
| 250 | Shroomlight |
| 10 | Nether Sprouts |
| 6 | Crimson Roots, Warped Roots |
| 3 | Nether Wart Block, Warped Wart Block |

### Coral

| XP | Blocks |
| ---: | --- |
| 175 | Horn Coral, Horn Coral Fan, Horn Coral Wall Fan |
| 120 | Fire Coral, Fire Coral Fan, Fire Coral Wall Fan |
| 90 | Brain Coral, Brain Coral Fan, Brain Coral Wall Fan |
| 80 | Tube Coral, Tube Coral Fan, Tube Coral Wall Fan |
| 75 | Bubble Coral, Bubble Coral Fan, Bubble Coral Wall Fan |
| 10 | All Dead Coral, Dead Coral Fan, and Dead Coral Wall Fan variants (Horn, Fire, Brain, Tube, Bubble) |

### Aquatic

| XP | Blocks |
| ---: | --- |
| 100 | Lily Pad |
| 10 | Seagrass, Tall Seagrass |
| 3 | Kelp, Kelp Plant |

### Other Herbalism Blocks

| XP | Blocks |
| ---: | --- |
| 200 | Bee Nest |
| 25 | Chorus Flower |
| 1 | Chorus Plant |

## Configurable Options

| File | Option | Default | Description |
| --- | --- | --- | --- |
| `herbalism_experience.toml` | `block_id = xp` | See [XP Gain](#xp-gain) | Unlisted or `0` blocks give no XP; restart the server to apply changes |
| `herbalism.toml` | `[double_drops]` | `max_chance = 1.0`, `max_level = 100`, `green_terra_triple_chance = 1.0` | Double Drops cap and Green Terra triple-drop chance |
| `herbalism.toml` | `[green_thumb]` | `crop_max_chance = 1.0`, `crop_max_level = 100`, `block_max_chance = 1.0`, `block_max_level = 100` | Crop replanting and block conversion scaling |
| `herbalism.toml` | `[shroom_thumb]` | `unlock_level = 15`, `max_chance = 0.50`, `max_level = 100` | Shroom Thumb unlock level and max conversion chance |
| `herbalism.toml` | `[hylian_luck]` | `unlock_level = 10`, `max_chance = 0.10`, `max_level = 100` | Hylian Luck scaling plus `bushes`/`flowers`/`pots` toggles and drop lists |
| `abilities.toml` | `[abilities.green_terra]` | See [Active Abilities](/guide/abilities) | Green Terra cooldown and duration settings |

A block ID cannot appear in more than one gathering skill's experience file (Mining, Woodcutting, Herbalism); otherwise all gathering experience files are backed up and reset to defaults.
