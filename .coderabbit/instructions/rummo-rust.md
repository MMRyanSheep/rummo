---
id: rummo-rust
paths:
  - "src/**/*.rs"
---

Rummo runs in single-threaded Wasm. Check the reviewed revision's Cargo.lock and rust-toolchain.toml. Apply the WIT 0.2.0 and EventRef guidance below only to pumpkin-plugin-api 0.3.x on wasm32-wasip3. The 0.2.x API on wasm32-wasip2 returns EventData directly. Rust 1.100 with Edition 2024 supports let-chains.
Review discipline (avoid hallucinations and false positives):
- Never suggest or assume Pumpkin host methods, WIT event fields, or crate features that are not verified in this repo or the matching API and WIT.
- Compare the merge base with the latest revision. Identify what the diff introduces or worsens, including new consequences of pre-existing behavior.
- For late drops, same-position event reordering or interrupted GUI replacement, show a reachable sequence using matching host code or a reproducer. An await point alone establishes neither callback cancellation nor event order.
- Only report concrete, actionable bugs introduced or left broken in the diff. Do not raise theoretical host-side concurrent-mutation races or mid-host-call crash scenarios when WIT `0.2.0` provides no transactional or compare-and-swap primitive to prevent them.
- Do not suggest Tokio, Rayon, threads, blocking sleeps, new Cargo dependencies, `pumpkin-plugin-api` bumps, `redb` table/key/skill-ID format changes (including recovery WAL/journals), or speculative abstractions.
- `Mutex::lock().expect("<name> lock")` is the project convention for mutex poisoning (not a forbidden `unwrap`/`expect`), as long as guards are released before `.await` and host/filesystem I/O.
- Do not suggest `play_sound` enum calls where the code uses `play_custom_sound` by string name (Pumpkin's host traps on `play_sound` enum values).
WIT `pumpkin:plugin@0.2.0` API boundaries (do not suggest nonexistent APIs):
- `ItemStack` reads/writes (`get_registry_key`, `get_count`, `set_count`, `with_count`, `clone`, `is_similar`, `get_components`, `set_component`) and `World`/`Inventory`/`PlayerInventory`/`Gui` mutations (`set_block_state`, `set_item`, `remove_item`, `set_all_items`, `set_helmet`, `open_gui`, `close_inventory`) are all `async func`; do not flag `.await` on them as unnecessary or suggest nonexistent sync variants.
- `world` has no atomic compare-and-swap block write (`set_block_state_if` / expected-state check). Do not suggest replacing `world.set_block_state` with `chunk.set_block_state`, which omits `BlockFlags` neighbor and client-listener notifications.
- `inventory` and `player-inventory` have no atomic compare-and-swap slot write, conditional remove (`remove_item_if`), conditional set-if-empty, or atomic slot-to-slot move.
- `InventoryClickEvent` and `InventoryCloseEvent` only expose `player` and `window_type` (no window/sync ID, title, or inventory handle).
- `Player` only exposes `has_open_inventory() -> bool` (no open-inventory getter or screen identity), and `Gui` exposes no close callback or viewer list.
- `BlockDropItemEvent` has no originating break-event ID.
Check these ordering assumptions against the matching Pumpkin host when relevant:
- `fire_blocking` awaits BOTH blocking and non-blocking (`blocking = false`) handlers before returning; therefore `BlockBreakEvent` handlers finish completely before `drop_loot` fires `BlockDropItemEvent`.
- `open_handled_screen_direct` synchronously closes any previous screen (`fire_blocking(InventoryCloseEvent)`) before installing the new screen.
