//! Momentum: spear hits can grant Speed to attackers that do not already have Speed.

use pumpkin_plugin_api::Player;
use pumpkin_plugin_api::host::status_effect::{StatusEffectInstance, StatusEffectType};

use super::config::MomentumConfig;

/// Activation chance at full attack strength, growing linearly from `unlock_level` up to `max_chance`.
pub(crate) fn base_chance(config: &MomentumConfig, level: u32) -> f64 {
    if level < config.unlock_level {
        return 0.0;
    }
    (config.base_chance + f64::from(level - config.unlock_level) * config.chance_multiplier)
        .min(config.max_chance)
}

/// Activation chance scaled by `attack_strength` (clamped to `0.0..=1.0`).
pub(crate) fn chance(config: &MomentumConfig, level: u32, attack_strength: f64) -> f64 {
    if !attack_strength.is_finite() || attack_strength <= 0.0 {
        return 0.0;
    }
    base_chance(config, level) * attack_strength.clamp(0.0, 1.0)
}

/// Speed duration in ticks for `level`, growing linearly from `unlock_level` up to `max_duration_ticks`.
pub(crate) fn duration_ticks(config: &MomentumConfig, level: u32) -> u32 {
    if level < config.unlock_level {
        return 0;
    }
    let delta = level - config.unlock_level;
    config
        .base_duration_ticks
        .saturating_add(delta.saturating_mul(config.duration_multiplier_ticks))
        .min(config.max_duration_ticks)
}

/// Builds the Speed status effect instance for `level`, or `None` when locked.
pub(crate) fn effect_for_level(
    config: &MomentumConfig,
    level: u32,
) -> Option<StatusEffectInstance> {
    let duration = duration_ticks(config, level);
    if duration == 0 {
        return None;
    }
    Some(StatusEffectInstance {
        effect_type: StatusEffectType::Speed,
        duration,
        amplifier: config.amplifier,
        ambient: false,
        show_particles: true,
        show_icon: true,
    })
}

/// Rolls Momentum for the attacking player, skipping dead players or players who already have Speed.
pub(crate) async fn try_apply_momentum(
    config: &MomentumConfig,
    attacker: &Player,
    level: u32,
    attack_strength: f64,
) {
    if !should_trigger(chance(config, level, attack_strength), fastrand::f64())
        || attacker.get_health() <= 0.0
        || attacker.has_effect(StatusEffectType::Speed)
    {
        return;
    }
    if let Some(effect) = effect_for_level(config, level) {
        attacker.add_effect(effect).await;
    }
}

fn should_trigger(chance: f64, roll: f64) -> bool {
    chance > 0.0 && roll < chance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_chance_linearly_from_unlock_level_to_max_chance() {
        let config = MomentumConfig::default();
        for (level, expected) in [
            (0, 0.0),
            (1, 0.05),
            (11, 0.10),
            (50, 0.295),
            (51, 0.30),
            (90, 0.495),
            (91, 0.50),
            (100, 0.50),
            (u32::MAX, 0.50),
        ] {
            assert!(
                (base_chance(&config, level) - expected).abs() < 1e-9,
                "level {level}"
            );
        }
    }

    #[test]
    fn scales_activation_chance_by_attack_strength() {
        let config = MomentumConfig::default();
        assert_eq!(chance(&config, 91, 0.0), 0.0);
        assert_eq!(chance(&config, 91, -0.5), 0.0);
        assert_eq!(chance(&config, 91, f64::NAN), 0.0);
        assert_eq!(chance(&config, 91, f64::INFINITY), 0.0);
        assert!((chance(&config, 91, 0.5) - 0.25).abs() < 1e-9);
        assert!((chance(&config, 91, 1.0) - 0.50).abs() < 1e-9);
        assert!((chance(&config, 91, 1.5) - 0.50).abs() < 1e-9);
    }

    #[test]
    fn scales_duration_linearly_from_unlock_level_to_max_duration() {
        let config = MomentumConfig::default();
        for (level, expected) in [
            (0, 0),
            (1, 40),
            (11, 80),
            (50, 236),
            (51, 240),
            (90, 396),
            (91, 400),
            (100, 400),
            (u32::MAX, 400),
        ] {
            assert_eq!(duration_ticks(&config, level), expected, "level {level}");
        }
    }

    #[test]
    fn builds_speed_iii_effect_with_scaled_duration() {
        let config = MomentumConfig::default();
        assert!(effect_for_level(&config, 0).is_none());

        let lv1 = effect_for_level(&config, 1).unwrap();
        assert_eq!(lv1.effect_type, StatusEffectType::Speed);
        assert_eq!(lv1.duration, 40);
        assert_eq!(lv1.amplifier, 2);
        assert!(!lv1.ambient);
        assert!(lv1.show_particles);
        assert!(lv1.show_icon);

        let lv91 = effect_for_level(&config, 91).unwrap();
        assert_eq!(lv91.effect_type, StatusEffectType::Speed);
        assert_eq!(lv91.duration, 400);
        assert_eq!(lv91.amplifier, 2);
    }

    #[test]
    fn triggers_only_when_roll_is_below_positive_chance() {
        assert!(!should_trigger(0.0, 0.0));
        assert!(should_trigger(0.05, 0.0));
        assert!(should_trigger(0.05, 0.049));
        assert!(!should_trigger(0.05, 0.05));
        assert!(!should_trigger(0.05, 0.50));
    }
}
