# Tridents

Attack living mobs and players with a vanilla Trident — either by swinging it in melee or throwing it — to gain Tridents XP.

## XP Gain

Tridents XP is awarded for both:

- **Melee swings**: attacking another player or living mob while holding a vanilla Trident (`minecraft:trident`) in your main hand.
- **Thrown hits**: hitting another player or living mob with a thrown trident (`Trident` damage type).

Experience scales with damage and target type:

- Against players (PvP): `floor(min(damage, max_damage) * multiplier)`
- Against mobs (PvE): `floor(min(damage, max_damage) * multiplier * 0.5)`

Restrictions:

- Self-hits, non-living entities, Armor Stands, and non-vanilla custom items award no XP.
- Melee swings negated by [Swords Counter Attack](/skills/swords#counter-attack) award no XP.

## Configurable Options

These settings live in `tridents.toml`. Restart the server for changes to take effect.

### `[experience]`

| Option | Default | Description |
| --- | ---: | --- |
| `multiplier` | `1.0` | Base damage-to-XP multiplier before PvE scaling (`0.0` disables Tridents XP) |
| `max_damage` | `100.0` | Maximum per-hit damage counted toward Tridents XP before PvE scaling |
