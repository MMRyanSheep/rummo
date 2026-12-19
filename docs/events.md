# Events

Handlers live in `src/events/` and are registered from `on_load`. To add one, follow
[guides/add-event-handler.md](guides/add-event-handler.md).

## Handlers

| File | Event | Priority | Blocking | What it does |
| --- | --- | --- | --- | --- |
| `attact_event.rs` | `EntityDamageByEntityEvent` | Normal | yes | Sword counters, combat experience, damage bonuses and on-hit effects |
| `entity_damage_event.rs` | `EntityDamageEvent` | Normal | yes | Acrobatics: fall experience, rolls and dodges |
| `block_break_event.rs` | `BlockBreakEvent` | Normal | no | Mining, woodcutting, and herbalism experience; Tree Feller when drops are off; clears broken brewing-stand ownership |
| `block_drop_item_event.rs` | `BlockDropItemEvent` | Highest | yes | Tree Feller with its drops; mining drop multiplier |
| `block_place_event.rs` | `BlockPlaceEvent` | Normal | no | Records placed ores |
| `right_click_air_event.rs` | `PlayerInteractEvent` | Normal | yes | Activates the ability that matches the held item |
| `right_click_block_event.rs` | `PlayerInteractEvent` | Normal | yes | Opens forging on an iron block; cracks bricks during Berserk |
| `inventory_open_event.rs` | `InventoryOpenEvent` | Normal | no | Tracks which brewing stand a player currently has open |
| `inventory_close_event.rs` | `InventoryCloseEvent` | Normal | yes | Clears open brewing-stand tracking and closes forging windows |
| `inventory_click_event.rs` | `InventoryClickEvent` | Normal | yes (forging) / no (alchemy) | Drives forging window clicks and tracks brewing-stand ingredient ownership |
| `inventory_drag_event.rs` | `InventoryDragEvent` | Normal | no | Records brewing-stand ingredient ownership on cursor drags |
| `brew_event.rs` | `BrewEvent` | Normal | no | Evaluates brewed potion stages and awards Alchemy experience to the tracked owner |
| `brewing_start_event.rs` | `BrewingStartEvent` | Normal | yes | Applies Catalysis brewing speed bonus by shortening `brewing_time` for the tracked online owner |
| `player_harvest_block_event.rs` | `PlayerHarvestBlockEvent` | Normal | no | Herbalism experience for right-click harvests (sweet berry bushes, bee nests) |
| `player_join_event.rs` | `PlayerJoinEvent` | Highest | yes | Loads skills, reapplies the mining bonus, removes stale modifiers, returns forging items |
| `player_leave_event.rs` | `PlayerLeaveEvent` | Highest | yes | Cleans up everything tracked for the player |

`interact_event.rs` is an empty placeholder. `player_index.rs` is not a handler: it maps entity IDs to player UUIDs and is
kept current by the join and leave handlers.

## Order inside a combat hit

`attact_event.rs` handles one hit in this order:

1. Ignore cancelled or harmless hits, and anything that is not a melee hit by a player or mob.
2. Roll the defender's sword counter. A countered hit is cancelled and gives the attacker nothing.
3. Stop here for mob attackers.
4. Choose the skill from the damage cause and held weapon: for spear attacks check main hand then off-hand for a spear; otherwise match main hand (empty for unarmed, or axe, sword, mace, or spear). Other items train nothing.
5. Award experience from the damage **before** bonuses (full against players, half against other entities).
6. Apply the skill's bonuses and effects, then write the event back if the damage changed.

## Order inside a block break

The break event fires before the drop event, and both consult `placed_ore_tracker`:

- The break handler only checks whether the ore was recently placed (`can_gain_experience`).
- The drop handler checks and **consumes** the record (`can_multiply_drops`).

Consuming it in the break handler would let placed ores have their drops multiplied.
Drops that include a container item are left alone, so that stored contents are never duplicated.
