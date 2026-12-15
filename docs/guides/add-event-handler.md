# Add an event handler

Background: [events.md](../events.md) and [pumpkin-api.md](../pumpkin-api.md#events).

1. Create `src/events/<name>_event.rs`, starting from the closest existing handler. `block_place_event.rs` is the
   smallest; `entity_damage_event.rs` shows how to modify an event.
2. Write a `register(context, ...)` function and a struct that implements `EventHandler<...>`.
3. Choose the registration deliberately:
   - `blocking = true` only if the handler edits or cancels the event, or must finish before the host continues.
   - A priority other than `Normal` only if the order relative to other handlers matters.
4. In `handle`, read with `event.get()` and return early on cancelled or irrelevant events before any expensive call.
5. Call `event.set(data)` only if something changed, and log a failure with `tracing::error!`.
6. Declare the module in `src/events/mod.rs` and call `register` from `on_load`.
7. Add the handler to the table in [events.md](../events.md#handlers).
