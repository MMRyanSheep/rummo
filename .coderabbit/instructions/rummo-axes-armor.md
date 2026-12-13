---
id: rummo-axes-armor
paths:
  - "src/skills/axes/armor.rs"
---

Do not suggest replacing custom durability calculation with `Player::damage_item_in_slot`; `damage_item_in_slot` applies Unbreaking and vanilla damage/break events, changing the intended Axes armor-wear mechanics.
