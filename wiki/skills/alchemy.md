# Alchemy

Brew vanilla potions in a Brewing Stand to gain Alchemy XP. Currently only XP gain and level progression are implemented; passive effects are not yet available.

## XP Gain

Whenever a brew completes, XP is awarded for **each successfully brewed potion bottle** (up to 3 per brew) according to its brewing stage.

| Stage | Default XP (per Bottle) | Total for 3 Bottles | Example Recipes |
| --- | ---: | ---: | --- |
| Stage 1 (`stage_1`) | 666 | 1,998 | Base potions from Water Bottles (Awkward, Mundane, Thick, Weakness, or Splash Water via Gunpowder) |
| Stage 2 (`stage_2`) | 1,111 | 3,333 | Primary effect potions from Awkward Potion + ingredient (Swiftness, Healing, Strength, Night Vision, Wind Charged, Weaving, Oozing, Infested, etc.), or Gunpowder on a Stage 1 potion / Dragon's Breath on Splash Water |
| Stage 3 (`stage_3`) | 1,750 | 5,250 | First modifier or corruption on a primary effect potion (Redstone for extended, Glowstone Dust for strong, Gunpowder for Splash, Fermented Spider Eye for corrupted variants), or Dragon's Breath on a Splash Stage 1 potion |
| Stage 4 (`stage_4`) | 2,250 | 6,750 | Second or further modifiers (e.g. Splash effect potion + Redstone/Glowstone/Fermented Spider Eye, Extended/Strong + Fermented Spider Eye, or Lingering potions via Dragon's Breath) |

Stage calculation rules:

- Each bottle's stage is determined by `potion_base_tier + container_tier + 1` (capped at Stage 4):
  - **Potion base tier**: Water = 0, Base (Awkward / Mundane / Thick) = 1, Primary effect = 2, Extended or Strong effect = 3.
  - **Container tier**: Regular Potion = 0, Splash Potion = 1, Lingering Potion = 2.
- Only valid vanilla brewing recipes award XP (for example, Potion of Luck is excluded).

### Brewing Stand Ownership

- XP is awarded to the **last player who manually placed a valid vanilla brewing ingredient into the top ingredient slot** of that Brewing Stand, provided they are online when the brew finishes.
- Ownership is kept in memory for **30 minutes** (refreshed after each brew while ingredients remain) and is cleared when the last ingredient is consumed, the stand is broken, or the server reloads/restarts.
- Hopper-fed stands without a recorded manual ingredient placement do not award XP.

## Configurable Options

These settings live under `[experience]` in `alchemy.toml`. Restart the server for changes to take effect. Set any stage to `0` to disable XP for that stage.

| Option | Default | Description |
| --- | ---: | --- |
| `stage_1` | `666` | XP per brewed bottle at Stage 1 |
| `stage_2` | `1111` | XP per brewed bottle at Stage 2 |
| `stage_3` | `1750` | XP per brewed bottle at Stage 3 |
| `stage_4` | `2250` | XP per brewed bottle at Stage 4 |
