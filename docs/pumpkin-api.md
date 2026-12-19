# Pumpkin Host Pitfalls & Deliberate Workarounds

Applies to `pumpkin-plugin-api` 0.3.x (WIT `pumpkin:plugin@0.2.0`) on single-threaded `wasm32-wasip3`. Check exact signatures in the Cargo registry source for the `Cargo.lock` version.

## Yielding and Revalidation

Callbacks interleave across `.await` **and** synchronous host/redb/filesystem calls (Clippy catches `.await` holding a `Mutex`, not sync host/FS calls).

- Release `Mutex` guards before any host or filesystem call.
- Revalidate state afterward (players may disconnect/reconnect, blocks may change, newer tasks may supersede yours). Reconnecting assigns a new entity ID to the same UUID; compare both to verify the same session.

## WIT & Host Boundaries

- **Async host methods:** `ItemStack` reads/writes and `World`/`Inventory`/`PlayerInventory`/`Gui` mutations are `async func` in WIT `0.2.0`; there are no sync equivalents.
- **No atomic CAS:** `World`, `Inventory`, and `PlayerInventory` have no compare-and-swap or conditional move/remove. Use a single `set_all_items` for multi-slot updates.
- **Events:**
  - `EventRef::set(data)` only takes effect when registered with `blocking = true`.
  - `fire_blocking` awaits both blocking and non-blocking handlers before returning, so `BlockBreakEvent` always finishes before `BlockDropItemEvent`, and `open_handled_screen_direct` fires `InventoryCloseEvent` before opening the new screen.
  - `BlockDropItemEvent` has no originating break-event ID; `InventoryClickEvent`/`InventoryCloseEvent` only expose `player` and `window_type` (no window ID or handle); `Player` only exposes `has_open_inventory() -> bool`; `Gui` has no close callback or viewer list.
  - `EntityDamageByEntityEvent::cause` is the host's `Debug` string (recheck on Pumpkin upgrades).
- **Items & attributes:** Component reads return overrides only (unmodified tools lack `MaxDamage`; fall back to vanilla). Attribute modifiers persist on the player across disconnects; give each effect a unique ID and strip stale ones on join.
- **Commands:** Pumpkin attaches a permission node to the root command only; staff subcommands must check their own node and OP level in `can_execute`.

## Deliberate Non-Vanilla Workarounds

Do not "simplify" these to vanilla host helpers:

- `src/skills/axes/armor.rs`: computes durability manually; `Player::damage_item_in_slot` applies Unbreaking and vanilla break events.
- `src/skills/unarmed/disarm.rs`: writes directly to storage slots `9..36`; `Inventory::add_item` / `PlayerInventory::give_item` fills the hotbar first (handing the weapon back).
- `src/events/block_drop_item_event.rs`: never re-queues `PENDING_DROPS` on `event.set(data)` failure (would attach old drops to an unrelated future break at the same position).
