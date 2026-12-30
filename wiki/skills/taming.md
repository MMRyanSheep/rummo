# Taming

Tame animals and fight alongside your tamed wolves to gain Taming XP.

## XP Gain

### Taming Mobs

Taming a mob awards Taming XP based on the mob type:

| Mob | Default XP |
| --- | ---: |
| Wolf | 250 |
| Cat / Ocelot / Parrot | 500 |
| Horse / Donkey / Mule / Skeleton Horse / Zombie Horse / Llama / Trader Llama / Camel | 525 |
| Other tameable mobs (`default`) | 250 |

### Pet Combat

When a tamed wolf deals melee damage to another living entity (excluding its own owner, itself, and Armor Stands), its online owner receives Taming XP:

- Against players (PvP): `floor(min(damage, max_damage) * multiplier)`
- Against mobs (PvE): `floor(min(damage, max_damage) * multiplier * 0.5)`
- Hits negated by [Counter Attack](/skills/swords#counter-attack) award no XP.

## Configurable Options

These settings live in `taming.toml`. Restart the server for changes to take effect.

### `[tame_experience]`

Set any mob entry to `0` to disable Taming XP for that mob.

| Option | Default | Description |
| --- | ---: | --- |
| `wolf` | `250` | XP awarded when taming a Wolf |
| `cat` | `500` | XP awarded when taming a Cat |
| `ocelot` | `500` | XP awarded when taming an Ocelot |
| `parrot` | `500` | XP awarded when taming a Parrot |
| `horse` | `525` | XP awarded when taming a Horse |
| `donkey` | `525` | XP awarded when taming a Donkey |
| `mule` | `525` | XP awarded when taming a Mule |
| `skeleton_horse` | `525` | XP awarded when taming a Skeleton Horse |
| `zombie_horse` | `525` | XP awarded when taming a Zombie Horse |
| `llama` | `525` | XP awarded when taming a Llama |
| `trader_llama` | `525` | XP awarded when taming a Trader Llama |
| `camel` | `525` | XP awarded when taming a Camel |
| `default` | `250` | Fallback XP for any other tameable mob |

### `[combat_experience]`

| Option | Default | Description |
| --- | ---: | --- |
| `multiplier` | `1.0` | Damage-to-XP multiplier before PvE scaling (`0.0` disables pet combat XP) |
| `max_damage` | `100.0` | Maximum per-hit damage counted toward Taming XP before PvE scaling |
