# Crossbows

Shoot living mobs and players with arrows from vanilla crossbows to gain Crossbows XP. Longer shots earn higher distance multipliers.

## XP Gain

When an arrow shot from a vanilla crossbow deals `Arrow` damage to another player or a living mob (excluding yourself and Armor Stands), Crossbows XP is scaled by both damage and the 3D Euclidean distance from the launch position to the target:

- Distance multiplier: `1.0 + (min(distance, max_distance) / max_distance) * (max_distance_multiplier - 1.0)` (by default `1.0x` at 0 blocks, `+0.025x` per block, capped at `2.25x` at `50` blocks and beyond)
- Against players (PvP): `floor(min(damage, max_damage) * multiplier * distance_multiplier)`
- Against mobs (PvE): `floor(min(damage, max_damage) * multiplier * distance_multiplier * 0.5)`
- Multishot arrows and Piercing hits each earn XP using their recorded launch position.
- Firework rockets, arrows from bows or custom weapons, and arrows that hit targets in a different dimension do not grant Crossbows XP.

## Configurable Options

These settings live in `crossbows.toml`. Restart the server for changes to take effect.

### `[experience]`

| Option | Default | Description |
| --- | ---: | --- |
| `multiplier` | `1.0` | Base damage-to-XP multiplier before distance and PvE scaling (`0.0` disables Crossbows XP) |
| `max_damage` | `100.0` | Maximum per-hit damage counted toward Crossbows XP before distance and PvE scaling |
| `max_distance` | `50.0` | 3D distance in blocks at which the maximum distance multiplier is reached (`0.0` disables distance bonus) |
| `max_distance_multiplier` | `2.25` | Maximum distance multiplier applied at or beyond `max_distance` blocks (`1.0` or higher) |
