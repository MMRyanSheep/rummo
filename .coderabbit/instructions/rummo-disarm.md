---
id: rummo-disarm
paths:
  - "src/skills/unarmed/disarm.rs"
---

Do not suggest `Inventory::add_item` or `PlayerInventory::give_item` as the primary placement path for disarmed items; vanilla insertion fills hotbar slots first and would return the item to the target's hotbar instead of storage slots `9..36`.
