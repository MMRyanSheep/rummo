//! Limit Break: reusable armor durability damage mechanic shared across combat skills.

use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::task::Poll;

use pumpkin_plugin_api::wit::pumpkin::plugin::data_components::DataComponent;
use pumpkin_plugin_api::{ItemStack, Player, PlayerInventory};
use serde::Deserialize;

/// Per-skill configuration for Limit Break trigger chance and armor durability damage scaling.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct LimitBreakConfig {
    /// Minimum skill level required to trigger Limit Break (inclusive).
    pub(crate) unlock_level: u32,
    /// Skill level at which trigger chance and durability loss cap.
    pub(crate) max_level: u32,
    /// Trigger chance at `unlock_level` (`0.0..=1.0`).
    pub(crate) base_chance: f64,
    /// Trigger chance at `max_level` (`base_chance..=1.0`).
    pub(crate) max_chance: f64,
    /// Flat base armor durability loss applied before per-level scaling.
    pub(crate) base_damage: f32,
    /// Additional armor durability loss per skill level up to `max_level`.
    pub(crate) damage_per_level: f32,
}

impl Default for LimitBreakConfig {
    fn default() -> Self {
        Self {
            unlock_level: 1,
            max_level: 100,
            base_chance: 0.0,
            max_chance: 0.325,
            base_damage: 0.0,
            damage_per_level: 3.0,
        }
    }
}

impl LimitBreakConfig {
    /// Validates config fields for skill TOML loaders, prefixing error messages with `section`.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Used by skill configs that embed LimitBreakConfig"
        )
    )]
    pub(crate) fn validate(&self, section: &str) -> std::result::Result<(), String> {
        if self.unlock_level == 0 {
            return Err(format!("{section}.unlock_level of at least 1"));
        }
        if self.max_level < self.unlock_level {
            return Err(format!(
                "{section}.max_level of at least {section}.unlock_level"
            ));
        }
        if !(0.0..=1.0).contains(&self.base_chance) {
            return Err(format!("{section}.base_chance from 0.0 to 1.0"));
        }
        if !(self.base_chance..=1.0).contains(&self.max_chance) {
            return Err(format!(
                "{section}.max_chance from {section}.base_chance to 1.0"
            ));
        }
        if !self.base_damage.is_finite() || self.base_damage < 0.0 {
            return Err(format!("a finite non-negative {section}.base_damage"));
        }
        if !self.damage_per_level.is_finite() || self.damage_per_level < 0.0 {
            return Err(format!("a finite non-negative {section}.damage_per_level"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum ArmorSlot {
    Boots,
    Leggings,
    Chestplate,
    Helmet,
}

impl ArmorSlot {
    fn get(self, inventory: &PlayerInventory) -> Option<ItemStack> {
        match self {
            Self::Boots => inventory.get_boots(),
            Self::Leggings => inventory.get_leggings(),
            Self::Chestplate => inventory.get_chestplate(),
            Self::Helmet => inventory.get_helmet(),
        }
    }

    async fn set(self, inventory: &PlayerInventory, item: Option<ItemStack>) {
        match self {
            Self::Boots => inventory.set_boots(item).await,
            Self::Leggings => inventory.set_leggings(item).await,
            Self::Chestplate => inventory.set_chestplate(item).await,
            Self::Helmet => inventory.set_helmet(item).await,
        }
    }
}

/// Trigger chance for `level`, linearly interpolated from `base_chance` at `unlock_level` to
/// `max_chance` at `max_level`.
pub(crate) fn chance(config: &LimitBreakConfig, level: u32) -> f64 {
    if level < config.unlock_level
        || !config.base_chance.is_finite()
        || !config.max_chance.is_finite()
    {
        return 0.0;
    }
    if config.max_level <= config.unlock_level {
        return config.max_chance.clamp(0.0, 1.0);
    }
    let clamped = level.clamp(config.unlock_level, config.max_level);
    let progress = f64::from(clamped - config.unlock_level)
        / f64::from(config.max_level - config.unlock_level);
    (config.base_chance + progress * (config.max_chance - config.base_chance)).clamp(0.0, 1.0)
}

/// Armor durability loss applied per equipped armor piece when Limit Break triggers at `level`.
pub(crate) fn durability_loss(config: &LimitBreakConfig, level: u32) -> i32 {
    if level < config.unlock_level
        || !config.base_damage.is_finite()
        || !config.damage_per_level.is_finite()
    {
        return 0;
    }
    let capped_level = level.min(config.max_level);
    let loss = f64::from(config.base_damage)
        + f64::from(capped_level) * f64::from(config.damage_per_level);
    if !loss.is_finite() || loss <= 0.0 {
        return 0;
    }
    loss.min(f64::from(i32::MAX)) as i32
}

/// Rolls Limit Break for `level` using `config` and, on success, applies durability loss to every
/// equipped armor piece on `target`.
///
/// Returns `true` if Limit Break triggered and modified or broke at least one armor piece.
pub(crate) async fn try_limit_break(
    config: &LimitBreakConfig,
    target: &Player,
    level: u32,
) -> bool {
    let trigger_chance = chance(config, level);
    let loss = durability_loss(config, level);
    if trigger_chance <= 0.0 || loss == 0 || !should_trigger(trigger_chance, fastrand::f64()) {
        return false;
    }
    wear_player_armor(target, loss).await
}

/// Applies `durability_loss` to every equipped armor piece on `player`, breaking pieces whose
/// remaining durability drops below zero.
///
/// Returns `true` if at least one armor slot was modified or broken.
pub(crate) async fn wear_player_armor(player: &Player, durability_loss: i32) -> bool {
    if durability_loss <= 0 {
        return false;
    }

    let inventory = player.get_inventory();
    // WIT order: [boots, leggings, chestplate, helmet].
    let slots = [
        ArmorSlot::Boots,
        ArmorSlot::Leggings,
        ArmorSlot::Chestplate,
        ArmorSlot::Helmet,
    ];
    let contents = inventory.get_armor_contents();
    let mut futures: Vec<Pin<Box<dyn Future<Output = bool> + '_>>> = Vec::with_capacity(4);
    for (slot, stack) in slots.into_iter().zip(contents) {
        if let Some(stack) = stack {
            let inventory = &inventory;
            futures.push(Box::pin(async move {
                if let Some(update) = wear_stack(&stack, durability_loss).await
                    && let Some(current) = slot.get(inventory)
                    && stack.is_similar(current).await
                {
                    slot.set(inventory, update).await;
                    return true;
                }
                false
            }));
        }
    }
    if futures.is_empty() {
        return false;
    }
    let mut modified = false;
    poll_fn(|cx| {
        let mut index = 0;
        while index < futures.len() {
            if let Poll::Ready(changed) = futures[index].as_mut().poll(cx) {
                modified |= changed;
                drop(futures.swap_remove(index));
            } else {
                index += 1;
            }
        }
        if futures.is_empty() {
            Poll::Ready(modified)
        } else {
            Poll::Pending
        }
    })
    .await
}

fn should_trigger(chance: f64, roll: f64) -> bool {
    chance > 0.0 && roll < chance
}

/// Returns the slot update, with an empty slot for broken armor, leaving `stack` unchanged for revalidation.
async fn wear_stack(stack: &ItemStack, durability_loss: i32) -> Option<Option<ItemStack>> {
    let mut damage = 0;
    let mut max_damage = None;
    for component in stack.get_components().await {
        match component.component {
            DataComponent::Damage => damage = decode_durability(&component.value)?,
            DataComponent::MaxDamage => max_damage = Some(decode_durability(&component.value)?),
            _ => {}
        }
    }

    // The host exposes component overrides, so an unmodified stack needs the item default.
    let max_damage = match max_damage {
        Some(value) => value,
        None => vanilla_max_damage(&stack.get_registry_key().await)?,
    };
    if max_damage == 0 {
        return None;
    }
    let Some(new_damage) = damage_armor(damage, max_damage, durability_loss) else {
        return Some(None);
    };
    let updated = stack.clone().await;
    updated
        .set_component(DataComponent::Damage, encode_durability(new_damage))
        .await;
    Some(Some(updated))
}

fn damage_armor(damage: i32, max_damage: i32, durability_loss: i32) -> Option<i32> {
    damage
        .checked_add(durability_loss)
        .filter(|new_damage| *new_damage <= max_damage)
}

fn vanilla_max_damage(key: &str) -> Option<i32> {
    let key = key.strip_prefix("minecraft:").unwrap_or(key);
    if key == "elytra" {
        return Some(432);
    }

    let (material, piece) = key.split_once('_')?;
    let material_multiplier = match material {
        "leather" => 5,
        "golden" => 7,
        "copper" => 11,
        "chainmail" | "iron" => 15,
        "turtle" if piece == "helmet" => 25,
        "diamond" => 33,
        "netherite" => 37,
        _ => return None,
    };
    let piece_durability = match piece {
        "helmet" => 11,
        "chestplate" => 16,
        "leggings" => 15,
        "boots" => 13,
        _ => return None,
    };
    Some(material_multiplier * piece_durability)
}

fn decode_durability(bytes: &[u8]) -> Option<i32> {
    let mut value = 0u32;
    for (index, &byte) in bytes.iter().enumerate() {
        if index == 4 && byte > 0x07 {
            return None;
        }
        value |= u32::from(byte & 0x7f) << (index * 7);
        if byte & 0x80 == 0 {
            return (index + 1 == bytes.len()).then_some(value as i32);
        }
    }
    None
}

fn encode_durability(mut value: i32) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(5);
    while value >= 0x80 {
        bytes.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breaks_armor_only_when_remaining_durability_would_be_negative() {
        assert_eq!(damage_armor(149, 250, 100), Some(249));
        assert_eq!(damage_armor(150, 250, 100), Some(250));
        assert_eq!(damage_armor(151, 250, 100), None);
        assert_eq!(damage_armor(i32::MAX, i32::MAX, 1), None);
    }

    #[test]
    fn scales_default_curve_to_level_100() {
        let config = LimitBreakConfig::default();

        assert_eq!(chance(&config, 0), 0.0);
        assert_eq!(chance(&config, 1), 0.0);
        assert!((chance(&config, 100) - 0.325).abs() < 1e-9);
        assert!((chance(&config, u32::MAX) - 0.325).abs() < 1e-9);

        assert_eq!(durability_loss(&config, 0), 0);
        assert_eq!(durability_loss(&config, 1), 3);
        assert_eq!(durability_loss(&config, 50), 150);
        assert_eq!(durability_loss(&config, 100), 300);
        assert_eq!(durability_loss(&config, u32::MAX), 300);
    }

    #[test]
    fn supports_custom_unlock_level_base_chance_and_base_damage() {
        let config = LimitBreakConfig {
            unlock_level: 20,
            max_level: 100,
            base_chance: 0.10,
            max_chance: 0.50,
            base_damage: 10.0,
            damage_per_level: 1.5,
        };
        assert!(config.validate("limit_break").is_ok());

        assert_eq!(chance(&config, 19), 0.0);
        assert!((chance(&config, 20) - 0.10).abs() < 1e-9);
        assert!((chance(&config, 60) - 0.30).abs() < 1e-9);
        assert!((chance(&config, 100) - 0.50).abs() < 1e-9);
        assert!((chance(&config, 200) - 0.50).abs() < 1e-9);

        assert_eq!(durability_loss(&config, 19), 0);
        assert_eq!(durability_loss(&config, 20), 40);
        assert_eq!(durability_loss(&config, 60), 100);
        assert_eq!(durability_loss(&config, 100), 160);
        assert_eq!(durability_loss(&config, 200), 160);
    }

    #[test]
    fn handles_flat_single_level_curve_and_invalid_numbers() {
        let flat = LimitBreakConfig {
            unlock_level: 50,
            max_level: 50,
            base_chance: 0.25,
            max_chance: 0.25,
            base_damage: 40.0,
            damage_per_level: 0.0,
        };
        assert!(flat.validate("limit_break").is_ok());
        assert_eq!(chance(&flat, 49), 0.0);
        assert!((chance(&flat, 50) - 0.25).abs() < 1e-9);
        assert_eq!(durability_loss(&flat, 49), 0);
        assert_eq!(durability_loss(&flat, 50), 40);

        let nan_config = LimitBreakConfig {
            base_chance: f64::NAN,
            damage_per_level: f32::NAN,
            ..LimitBreakConfig::default()
        };
        assert_eq!(chance(&nan_config, 50), 0.0);
        assert_eq!(durability_loss(&nan_config, 50), 0);
    }

    #[test]
    fn triggers_only_when_roll_is_below_positive_chance() {
        assert!(!should_trigger(0.0, 0.0));
        assert!(should_trigger(0.25, 0.0));
        assert!(should_trigger(0.25, 0.249));
        assert!(!should_trigger(0.25, 0.25));
        assert!(!should_trigger(0.25, 0.75));
    }

    #[test]
    fn validates_and_deserializes_limit_break_config() {
        let partial: LimitBreakConfig =
            toml::from_str("unlock_level = 10\nmax_chance = 0.4\n").unwrap();
        assert!(partial.validate("limit_break").is_ok());
        assert_eq!(partial.unlock_level, 10);
        assert_eq!(partial.max_level, 100);
        assert_eq!(partial.base_chance, 0.0);
        assert_eq!(partial.max_chance, 0.4);
        assert_eq!(partial.base_damage, 0.0);
        assert_eq!(partial.damage_per_level, 3.0);

        for invalid in [
            "unlock_level = 0",
            "unlock_level = 50\nmax_level = 40",
            "base_chance = -0.1",
            "base_chance = 1.1",
            "base_chance = nan",
            "base_chance = 0.5\nmax_chance = 0.3",
            "max_chance = 1.1",
            "max_chance = inf",
            "base_damage = -1.0",
            "base_damage = nan",
            "damage_per_level = -0.5",
            "damage_per_level = inf",
        ] {
            let parsed: LimitBreakConfig = toml::from_str(invalid).unwrap();
            assert!(parsed.validate("limit_break").is_err(), "{invalid}");
        }
    }

    #[test]
    fn encodes_durability_components_as_varints() {
        assert_eq!(encode_durability(400), [0x90, 0x03]);
        for value in [0, 100, 127, 128, 400, i32::MAX] {
            assert_eq!(decode_durability(&encode_durability(value)), Some(value));
        }
        assert_eq!(decode_durability(&[0x80]), None);
        assert_eq!(decode_durability(&[0xff, 0xff, 0xff, 0xff, 0x08]), None);
    }

    #[test]
    fn resolves_vanilla_armor_max_durability() {
        assert_eq!(vanilla_max_damage("minecraft:elytra"), Some(432));
        assert_eq!(
            vanilla_max_damage("minecraft:diamond_chestplate"),
            Some(528)
        );
        assert_eq!(vanilla_max_damage("minecraft:netherite_boots"), Some(481));
        assert_eq!(vanilla_max_damage("minecraft:turtle_helmet"), Some(275));
        assert_eq!(vanilla_max_damage("minecraft:turtle_chestplate"), None);
        assert_eq!(vanilla_max_damage("minecraft:diamond_sword"), None);
    }
}
