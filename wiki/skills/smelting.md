# Smelting

**Smelting** is a **child skill** that improves **Furnaces**, **Blast Furnaces**, and **Smokers** with bonus vanilla XP on extraction, longer fuel burn times, and extra ore output.

## How Smelting Levels Work

Smelting cannot earn XP directly. Its level is derived automatically from its parent skills:

- `Smelting Lv = floor((Mining Lv + Forging Lv) / 2)`
- Use `/smelting` to view your derived level, parent skill breakdown, unlocked sub-skills, and live stats.

## Furnace Ownership

**Fuel Efficiency** and **Second Smelt** apply to any Furnace, Blast Furnace, or Smoker that you manually supply with input items or fuel (via click, shift-click, number-key swap, or drag) while you are online.

- Ownership lasts for **30 minutes** of inactivity, refreshes whenever that furnace burns fuel or smelts an item, and clears when the furnace is broken.
- **Understanding the Art** uses the Smelting level of the player who extracts the finished items from the output slot.

## Understanding the Art

Multiplies the vanilla experience points awarded when extracting smelted items from a Furnace, Blast Furnace, or Smoker. With default settings:

- Active from **level 1**, scaling linearly from **1.00x** base up to **4.00x** at **level 100**.

| Smelting Level | Furnace XP Multiplier |
| ---: | ---: |
| 1 | 1.03x |
| 25 | 1.75x |
| 50 | 2.50x |
| 75 | 3.25x |
| 100 | 4.00x |

## Fuel Efficiency

Starting at **level 10** (configurable), increases the burn duration of fuel consumed in furnaces you own. With default settings:

- Scales linearly from **1.30x** at level 10 up to **4.00x** at **level 100**.
- Adjusted burn time is capped at **32,767 ticks** to match Minecraft's 16-bit furnace timer limit.

| Smelting Level | Fuel Multiplier | Coal (`1,600` ticks) | Lava Bucket (`20,000` ticks) |
| ---: | ---: | ---: | ---: |
| 1–9 | 1.00x (Locked) | 1,600 ticks | 20,000 ticks |
| 10 | 1.30x | 2,080 ticks | 26,000 ticks |
| 50 | 2.50x | 4,000 ticks | 32,767 ticks (cap) |
| 100 | 4.00x | 6,400 ticks | 32,767 ticks (cap) |

## Second Smelt

Gives a chance to produce **1 extra smelted result** when smelting whitelisted ores and raw ores in furnaces you own:

- Active from **level 1**, scaling linearly from **1.00%** at level 1 up to **100.00%** at **level 100**.
- The bonus item is placed directly into the output slot when space permits, or dropped naturally at the furnace when the output stack is full.
- By default, eligible inputs cover all vanilla raw ores, overworld/deepslate ores, Nether Gold Ore, Nether Quartz Ore, and Ancient Debris.

## Configurable Options

Smelting is configured in `smelting.toml`:

- `[understanding_the_art]`: `unlock_level`, `max_level`, `min_multiplier`, `max_multiplier`
- `[fuel_efficiency]`: `unlock_level`, `max_level`, `min_multiplier`, `max_multiplier`
- `[second_smelt]`: `unlock_level`, `max_level`, `max_chance`, `sources`
