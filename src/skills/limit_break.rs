//! Limit Break: reusable armor durability damage mechanic shared across combat skills.

use std::pin::pin;

use pumpkin_plugin_api::Player;
use pumpkin_plugin_api::world::EquipmentSlot;
use serde::Deserialize;

use crate::async_batch::run_concurrent_pinned;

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

const ARMOR_SLOTS: [EquipmentSlot; 4] = [
    EquipmentSlot::Feet,
    EquipmentSlot::Legs,
    EquipmentSlot::Chest,
    EquipmentSlot::Head,
];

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
/// Returns `true` if Limit Break triggered and broke at least one armor piece.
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

/// Applies `durability_loss` to every equipped armor piece on `player` via
/// [`Player::damage_item_in_slot`], respecting Unbreaking, firing item damage/break events, and
/// syncing the inventory.
///
/// Returns `true` if at least one armor piece broke.
pub(crate) async fn wear_player_armor(player: &Player, durability_loss: i32) -> bool {
    if durability_loss <= 0 {
        return false;
    }

    let [feet, legs, chest, head] =
        ARMOR_SLOTS.map(|slot| Some(player.damage_item_in_slot(slot, durability_loss)));
    let mut pending = [pin!(feet), pin!(legs), pin!(chest), pin!(head)];
    let mut broke = false;
    run_concurrent_pinned(&mut pending, |item_broke| broke |= item_broke).await;
    broke
}

fn should_trigger(chance: f64, roll: f64) -> bool {
    chance > 0.0 && roll < chance
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
