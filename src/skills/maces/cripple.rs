//! Cripple: mace hits can inflict Slowness on targets that are not already slowed.

use pumpkin_plugin_api::host::status_effect::{StatusEffectInstance, StatusEffectType};
use pumpkin_plugin_api::{LivingEntity, Player};

use super::config::CrippleConfig;

/// Attack charge factor used until the host API exposes weapon attack cooldown progress.
pub(crate) const FULL_ATTACK_STRENGTH: f64 = 1.0;

/// Activation chance at full attack strength, growing linearly from `unlock_level` up to `max_chance`.
pub(crate) fn base_chance(config: &CrippleConfig, level: u32) -> f64 {
    if level < config.unlock_level {
        return 0.0;
    }
    (config.base_chance + f64::from(level - config.unlock_level) * config.chance_multiplier)
        .min(config.max_chance)
}

/// Activation chance scaled by `attack_strength` (clamped to `0.0..=1.0`).
pub(crate) fn chance(config: &CrippleConfig, level: u32, attack_strength: f64) -> f64 {
    if !attack_strength.is_finite() || attack_strength <= 0.0 {
        return 0.0;
    }
    base_chance(config, level) * attack_strength.clamp(0.0, 1.0)
}

/// Builds the Slowness status effect instance for a player or non-player living target.
pub(crate) fn effect_for_target(
    config: &CrippleConfig,
    target_is_player: bool,
) -> StatusEffectInstance {
    let (duration, amplifier) = if target_is_player {
        (config.pvp_duration_ticks, config.pvp_amplifier)
    } else {
        (config.pve_duration_ticks, config.pve_amplifier)
    };
    StatusEffectInstance {
        effect_type: StatusEffectType::Slowness,
        duration,
        amplifier,
        ambient: false,
        show_particles: true,
        show_icon: true,
    }
}

/// Rolls Cripple against a player target, skipping dead or already-slowed players.
pub(crate) async fn try_cripple_player(
    config: &CrippleConfig,
    target: &Player,
    level: u32,
    attack_strength: f64,
) {
    if !should_trigger(chance(config, level, attack_strength), fastrand::f64())
        || target.get_health() <= 0.0
        || target.has_effect(StatusEffectType::Slowness)
    {
        return;
    }
    target.add_effect(effect_for_target(config, true)).await;
}

/// Rolls Cripple against a non-player living entity, skipping dead or already-slowed targets.
pub(crate) async fn try_cripple_living(
    config: &CrippleConfig,
    target: &LivingEntity,
    level: u32,
    attack_strength: f64,
) {
    if !should_trigger(chance(config, level, attack_strength), fastrand::f64())
        || target.is_dead()
        || target.has_effect(StatusEffectType::Slowness)
    {
        return;
    }
    target.add_effect(effect_for_target(config, false)).await;
}

fn should_trigger(chance: f64, roll: f64) -> bool {
    chance > 0.0 && roll < chance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_linearly_from_unlock_level_to_max_chance() {
        let config = CrippleConfig::default();
        for (level, expected) in [
            (0, 0.0),
            (1, 0.0),
            (4, 0.0),
            (5, 0.10),
            (20, 0.1465),
            (40, 0.2085),
            (79, 0.3294),
            (80, 0.33),
            (100, 0.33),
            (u32::MAX, 0.33),
        ] {
            assert!(
                (base_chance(&config, level) - expected).abs() < 1e-9,
                "level {level}"
            );
        }
    }

    #[test]
    fn scales_activation_chance_by_attack_strength() {
        let config = CrippleConfig::default();
        assert_eq!(chance(&config, 80, 0.0), 0.0);
        assert_eq!(chance(&config, 80, -0.5), 0.0);
        assert_eq!(chance(&config, 80, f64::NAN), 0.0);
        assert_eq!(chance(&config, 80, f64::INFINITY), 0.0);
        assert!((chance(&config, 80, 0.5) - 0.165).abs() < 1e-9);
        assert!((chance(&config, 80, 1.0) - 0.33).abs() < 1e-9);
        assert!((chance(&config, 80, 1.5) - 0.33).abs() < 1e-9);
    }

    #[test]
    fn builds_slowness_ii_for_players_and_slowness_iii_for_mobs() {
        let config = CrippleConfig::default();

        let pvp = effect_for_target(&config, true);
        assert_eq!(pvp.effect_type, StatusEffectType::Slowness);
        assert_eq!(pvp.duration, 20);
        assert_eq!(pvp.amplifier, 1);
        assert!(!pvp.ambient);
        assert!(pvp.show_particles);
        assert!(pvp.show_icon);

        let pve = effect_for_target(&config, false);
        assert_eq!(pve.effect_type, StatusEffectType::Slowness);
        assert_eq!(pve.duration, 30);
        assert_eq!(pve.amplifier, 2);
        assert!(!pve.ambient);
        assert!(pve.show_particles);
        assert!(pve.show_icon);
    }

    #[test]
    fn triggers_only_when_roll_is_below_positive_chance() {
        assert!(!should_trigger(0.0, 0.0));
        assert!(should_trigger(0.10, 0.0));
        assert!(should_trigger(0.10, 0.099));
        assert!(!should_trigger(0.10, 0.10));
        assert!(!should_trigger(0.10, 0.50));
    }
}
