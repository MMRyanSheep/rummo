pub(crate) mod config;
pub(crate) mod treasures;

use crate::keys::RegistryKey;

/// Returns whether `key` is a vanilla Minecraft shovel (rejecting custom namespaces).
pub(crate) fn is_shovel<'a>(key: impl Into<RegistryKey<'a>>) -> bool {
    matches!(
        key.into().vanilla(),
        Some(
            "wooden_shovel"
                | "stone_shovel"
                | "copper_shovel"
                | "iron_shovel"
                | "golden_shovel"
                | "diamond_shovel"
                | "netherite_shovel"
        )
    )
}

/// Scales block break Excavation XP when Giga Drill Breaker is active.
pub(crate) fn scaled_block_exp(base_exp: u32, giga_drill_breaker: bool, xp_multiplier: f64) -> u32 {
    if !giga_drill_breaker || base_exp == 0 || !xp_multiplier.is_finite() || xp_multiplier <= 1.0 {
        return base_exp;
    }
    let scaled = (f64::from(base_exp) * xp_multiplier).round();
    scaled.clamp(0.0, f64::from(u32::MAX)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_vanilla_shovels_and_rejects_other_items() {
        for key in [
            "wooden_shovel",
            "minecraft:wooden_shovel",
            "minecraft:stone_shovel",
            "minecraft:copper_shovel",
            "minecraft:iron_shovel",
            "minecraft:golden_shovel",
            "minecraft:diamond_shovel",
            "minecraft:netherite_shovel",
        ] {
            assert!(is_shovel(key), "{key}");
        }

        for key in [
            "minecraft:diamond_pickaxe",
            "minecraft:iron_axe",
            "minecraft:golden_hoe",
            "minecraft:air",
            "custom:diamond_shovel",
        ] {
            assert!(!is_shovel(key), "{key}");
        }
    }

    #[test]
    fn scales_block_experience_only_when_giga_drill_breaker_is_active() {
        assert_eq!(scaled_block_exp(40, false, 3.0), 40);
        assert_eq!(scaled_block_exp(40, true, 3.0), 120);
        assert_eq!(scaled_block_exp(90, true, 3.0), 270);
        assert_eq!(scaled_block_exp(20, true, 1.5), 30);
        assert_eq!(scaled_block_exp(0, true, 3.0), 0);
        assert_eq!(scaled_block_exp(u32::MAX, true, 3.0), u32::MAX);
        assert_eq!(scaled_block_exp(40, true, f64::NAN), 40);
        assert_eq!(scaled_block_exp(40, true, 0.5), 40);
    }
}
