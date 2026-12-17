# Herbalism

Harvest plants and mature crops to gain Herbalism XP. Currently only XP gain and level progression are implemented; passive effects and active abilities are not yet available.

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

A block ID cannot appear in more than one gathering skill's experience file (Mining, Woodcutting, Herbalism); otherwise all gathering experience files are backed up and reset to defaults.
