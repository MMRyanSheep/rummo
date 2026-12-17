# Forging

Right-clicking an iron block opens a 9x3 window that repairs a tool with its material. The main concern is that items are
never lost or duplicated while callbacks interleave.

## Files

| File | Responsibility |
| --- | --- |
| `src/skills/forging/mod.rs` | `ForgingOperation` and `classify_operation`; new kinds of forging are added here |
| `src/skills/forging/repair.rs` | Repair maths, tool and material tables, enchantment upgrades |
| `src/skills/forging/window.rs` | Window layout, sessions, item returns |
| `src/events/inventory_click_event.rs`, `src/events/inventory_close_event.rs` | Turns click and close events into session calls |

## Repair

The first slot takes one damaged vanilla pickaxe, axe or sword, the second its material. The forging level raises the
durability restored per unit and adds a chance to double it. At level 100 there is also a small chance to raise one
enchantment by a level, capped by `vanilla_max_enchantment_level`. Experience depends on the durability restored and on
the material. Components other than damage are copied to the result.

## Sessions

`SessionTable` holds the state of each player's window:

```text
(none) -> Opening -> Open -> (none)
                      |
                      +-- forging: clicks are refused; a close is deferred until it finishes
```

- **Busy.** While a window is opening, forging or closing, every click in it is cancelled.
- **Committing.** A forge prepares the result, checks that the session may still commit, then writes both inputs and the
  output with one `set_all_items`.
- **Button.** Input changes schedule one refresh for the next tick. A generation number discards outdated results.

## Returning items

When a window closes, its inventory moves to `pending_returns`. `return_reserved_items` places each item in an empty
player slot, or drops it at the player's feet if there is none. It clears the window slot only after delivery, and
anything undelivered stays pending until the player's next join or forging window. Pending items are in memory only.

If you change this code, keep these properties:

- Only one delivery per player runs at a time (`begin_return` and `ReturnGuard`).
- Items are never dropped for a player who has left.
- The guards `OpenGuard` and `ForgeGuard` restore the session when a callback is interrupted.
