use super::config::{HylianLuckConfig, HylianLuckGroupConfig};
use crate::keys::RegistryKey;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HylianLuckGroup {
    Bushes,
    Flowers,
    Pots,
}

/// Returns which Hylian Luck group a vanilla block key belongs to, if any.
pub(crate) fn block_group<'a>(block_id: impl Into<RegistryKey<'a>>) -> Option<HylianLuckGroup> {
    let block_id = block_id.into().vanilla()?;
    if block_id == "flower_pot" || block_id.starts_with("potted_") {
        return Some(HylianLuckGroup::Pots);
    }
    match block_id {
        "short_grass" | "tall_grass" | "fern" | "large_fern" | "dead_bush" | "short_dry_grass"
        | "tall_dry_grass" | "bush" | "oak_sapling" | "spruce_sapling" | "birch_sapling"
        | "jungle_sapling" | "acacia_sapling" | "dark_oak_sapling" | "cherry_sapling"
        | "pale_oak_sapling" | "mangrove_propagule" => Some(HylianLuckGroup::Bushes),
        "dandelion" | "golden_dandelion" | "poppy" | "blue_orchid" | "allium" | "azure_bluet"
        | "red_tulip" | "orange_tulip" | "white_tulip" | "pink_tulip" | "oxeye_daisy"
        | "cornflower" | "lily_of_the_valley" | "wither_rose" | "torchflower" | "sunflower"
        | "lilac" | "rose_bush" | "peony" | "pitcher_plant" | "open_eyeblossom"
        | "closed_eyeblossom" | "cactus_flower" | "pink_petals" | "wildflowers" => {
            Some(HylianLuckGroup::Flowers)
        }
        _ => None,
    }
}

/// Returns the configured group settings for `block_id` if that group is currently enabled.
pub(crate) fn enabled_group<'a, 'b>(
    config: &'a HylianLuckConfig,
    block_id: impl Into<RegistryKey<'b>>,
) -> Option<&'a HylianLuckGroupConfig> {
    let group = match block_group(block_id)? {
        HylianLuckGroup::Bushes => &config.bushes,
        HylianLuckGroup::Flowers => &config.flowers,
        HylianLuckGroup::Pots => &config.pots,
    };
    (group.enabled && !group.drops.is_empty()).then_some(group)
}

/// Reports whether `block_id` belongs to a currently enabled Hylian Luck group.
#[inline]
pub(crate) fn matches_enabled_block<'a>(
    config: &HylianLuckConfig,
    block_id: impl Into<RegistryKey<'a>>,
) -> bool {
    enabled_group(config, block_id).is_some()
}

/// Linear Hylian Luck chance in `[0.0, 1.0]` once `level >= unlock_level`.
pub(crate) fn chance(config: &HylianLuckConfig, level: u32) -> f64 {
    if level < config.unlock_level || config.max_level == 0 {
        return 0.0;
    }
    let ratio = f64::from(level.min(config.max_level)) / f64::from(config.max_level);
    (ratio * config.max_chance).clamp(0.0, 1.0)
}

/// Rolls a bonus item key for breaking `block_id` with a sword at the given Herbalism `level`.
pub(crate) fn roll_bonus_drop<'a, 'b>(
    config: &'a HylianLuckConfig,
    block_id: impl Into<RegistryKey<'b>>,
    level: u32,
) -> Option<&'a str> {
    roll_bonus_drop_with(
        config,
        block_id,
        level,
        fastrand::f64(),
        fastrand::usize(..),
    )
}

fn roll_bonus_drop_with<'a, 'b>(
    config: &'a HylianLuckConfig,
    block_id: impl Into<RegistryKey<'b>>,
    level: u32,
    chance_draw: f64,
    item_draw: usize,
) -> Option<&'a str> {
    let group = enabled_group(config, block_id)?;
    if chance_draw >= chance(config, level) {
        return None;
    }
    group
        .drops
        .get(item_draw % group.drops.len())
        .map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_bushes_flowers_and_pots() {
        for block in [
            "short_grass",
            "minecraft:short_grass",
            "tall_grass",
            "fern",
            "large_fern",
            "dead_bush",
            "oak_sapling",
            "cherry_sapling",
            "pale_oak_sapling",
            "mangrove_propagule",
        ] {
            assert_eq!(block_group(block), Some(HylianLuckGroup::Bushes), "{block}");
        }

        for block in [
            "dandelion",
            "poppy",
            "wither_rose",
            "sunflower",
            "torchflower",
            "pitcher_plant",
            "pink_petals",
            "wildflowers",
        ] {
            assert_eq!(
                block_group(block),
                Some(HylianLuckGroup::Flowers),
                "{block}"
            );
        }

        for block in [
            "flower_pot",
            "potted_poppy",
            "potted_oak_sapling",
            "potted_cactus",
        ] {
            assert_eq!(block_group(block), Some(HylianLuckGroup::Pots), "{block}");
        }

        for block in [
            "wheat",
            "dirt",
            "stone",
            "sugar_cane",
            "bee_nest",
            "custom:short_grass",
            "custom:potted_poppy",
        ] {
            assert_eq!(block_group(block), None, "{block}");
        }
    }

    #[test]
    fn enforces_unlock_level_and_scales_linearly() {
        let config = HylianLuckConfig::default();
        assert_eq!(chance(&config, 0), 0.0);
        assert_eq!(chance(&config, 9), 0.0);
        assert!((chance(&config, 10) - 0.01).abs() < 1e-12);
        assert!((chance(&config, 50) - 0.05).abs() < 1e-12);
        assert!((chance(&config, 100) - 0.10).abs() < 1e-12);
        assert!((chance(&config, 150) - 0.10).abs() < 1e-12);
    }

    #[test]
    fn respects_group_enabled_flags_and_picks_from_configured_drops() {
        let mut config = HylianLuckConfig::default();
        assert!(matches_enabled_block(&config, "short_grass"));
        assert!(matches_enabled_block(&config, "poppy"));
        assert!(!matches_enabled_block(&config, "flower_pot"));
        assert!(!matches_enabled_block(&config, "potted_poppy"));

        assert_eq!(
            roll_bonus_drop_with(&config, "short_grass", 100, 0.05, 0),
            Some("minecraft:melon_seeds")
        );
        assert_eq!(
            roll_bonus_drop_with(&config, "poppy", 100, 0.05, 2),
            Some("minecraft:apple")
        );
        assert_eq!(
            roll_bonus_drop_with(&config, "flower_pot", 100, 0.0, 0),
            None
        );

        config.pots.enabled = true;
        assert!(matches_enabled_block(&config, "flower_pot"));
        assert_eq!(
            roll_bonus_drop_with(&config, "potted_dandelion", 100, 0.05, 1),
            Some("minecraft:emerald")
        );
    }
}
