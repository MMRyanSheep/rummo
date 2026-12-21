# Salvage

**Salvage** is a **child skill** that lets you break down tools, weapons, armor, and utility gear at a **Gold Block** into base crafting materials and (at higher levels) extract enchantments onto **Enchanted Books**.

## How Salvage Levels Work

Salvage cannot earn XP directly. Its level is derived automatically from its parent skills.

- Currently derived from **Forging** (`Salvage Lv = Forging Lv`). Once **Fishing** is added, Salvage will automatically use `floor((Forging + Fishing) / 2)`.
- Use `/salvage` to view your derived level, parent skill breakdown, unlocked sub-skills, and live stats.

## How to Salvage

1. **Right-click a Gold Block** to open the Salvage window.
2. Place a single salvageable item in the left slot.
3. Once the button turns green, click it to salvage the item.
4. Collect the returned materials from the first output slot and any extracted Enchanted Book from the right output slot.

Both output slots must be empty before salvaging another item. Closing the window returns any leftover items to your inventory (or drops them at your feet if your inventory is full).

## Scrap Collector

Scrap Collector controls the fraction of base crafting materials recovered when salvaging. With default settings:

- Yield scales linearly from **25%** at level 1 to **100%** at level 100.
- Undamaged items always return at least **1** material (capped at the item's `max_quantity`).
- Item tier minimums apply by default: Wooden, Stone, Copper, Iron, Chainmail, Golden, Leather, and utility gear unlock at **level 1**; Diamond gear unlocks at **level 5**; Netherite gear unlocks at **level 10** and returns **1 Netherite Ingot** (`max_quantity = 1`).

| Salvage Level | Max Material Yield | Iron Chestplate (`max = 8`, undamaged) |
| ---: | ---: | ---: |
| 1 | 25.00% | 2 Iron Ingots |
| 35 | ~50.76% | 4 Iron Ingots |
| 70 | ~77.27% | 6 Iron Ingots |
| 100 | 100.00% | 8 Iron Ingots |

## Advanced Salvage

Starting at **level 35** (configurable), Advanced Salvage unlocks salvaging **damaged** items.

- Returned material count is `floor(max_quantity * remaining_durability_ratio * yield_ratio)`.
- If an item is too damaged to return at least 1 material (`0` calculated yield), the Salvage button remains red and the item cannot be salvaged.

## Arcane Salvage

Starting at **level 15** (configurable), each enchantment on a salvaged item rolls independently to be extracted onto a single **Enchanted Book**:

- **Full extraction:** keeps the exact enchantment level. Scales linearly from **5%** at level 15 to **35%** at level 100.
- **Partial extraction:** extracts the enchantment at `level - 1` (only applies to enchantments above level 1; level-1 enchantments such as Mending or Silk Touch require a full roll). Scales linearly from **5%** at level 15 to **20%** at level 100.
- **Curses** (`Binding Curse` and `Vanishing Curse`) are excluded by default (`extract_curses = false`).

## Configurable Options

Salvage is configured in `salvage.toml`:

- `[scrap_collector]`: `max_level`, `min_yield`, `max_yield`
- `[advanced_salvage]`: `unlock_level`
- `[arcane_salvage]`: `unlock_level`, `max_level`, `base_full_chance`, `max_full_chance`, `base_partial_chance`, `max_partial_chance`, `extract_curses`
- `[items.<item_id>]`: per-item `material`, `max_quantity`, and `min_level`
