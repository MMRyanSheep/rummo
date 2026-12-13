---
id: rummo-block-drops
paths:
  - "src/events/block_drop_item_event.rs"
---

For pumpkin-plugin-api 0.3.x, check the event type and blocking registration. After a successful get in a blocking handler, the Result type alone gives no evidence of a transient EventRef::set failure. Require a reachable rejection before recommending retries.
For cancelled drops, check whether discarding a matching entry prevents stale rewards. Flag a loss if the discarded entry can belong to a different break.
Do not suggest re-queuing `PENDING_DROPS` if `event.set(data)` fails; re-queuing would attach old drops to an unrelated future block break at the same position.
