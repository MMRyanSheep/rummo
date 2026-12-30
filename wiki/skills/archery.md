# Archery

Shoot living mobs and players with arrows from vanilla bows to gain Archery XP. Crossbows do not grant Archery XP.

## XP Gain

When an arrow shot by a player deals `Arrow` damage to another player or a living mob (excluding yourself and Armor Stands), Archery XP is scaled by both damage and the bow draw force (`force` from `EntityShootBowEvent`, clamped to `0.0..=1.0`):

- Against players (PvP): `floor(min(damage, max_damage) * multiplier * force_multiplier)`
- Against mobs (PvE): `floor(min(damage, max_damage) * multiplier * force_multiplier * 0.5)`
- If the draw force is below `min_force`, or the shot used a crossbow or a non-vanilla custom weapon, no XP is awarded.

## Configurable Options

These settings live in `archery.toml`. Restart the server for changes to take effect.

### `[experience]`

| Option | Default | Description |
| --- | ---: | --- |
| `multiplier` | `1.0` | Base damage-to-XP multiplier before force and PvE scaling (`0.0` disables Archery XP) |
| `max_damage` | `100.0` | Maximum per-hit damage counted toward Archery XP before force and PvE scaling |
| `min_force` | `0.0` | Minimum bow draw force (`0.0` to `1.0`) required to earn Archery XP |
