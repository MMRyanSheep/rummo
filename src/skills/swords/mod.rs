pub(crate) mod config;
pub(crate) mod counter;
pub(crate) mod effects;
pub(crate) mod rupture_manager;

use crate::vanilla_key;

pub(crate) fn is_sword(key: &str) -> bool {
    matches!(
        vanilla_key(key),
        Some(
            "wooden_sword"
                | "stone_sword"
                | "copper_sword"
                | "iron_sword"
                | "golden_sword"
                | "diamond_sword"
                | "netherite_sword"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_vanilla_swords() {
        for key in [
            "minecraft:wooden_sword",
            "minecraft:stone_sword",
            "minecraft:copper_sword",
            "minecraft:iron_sword",
            "minecraft:golden_sword",
            "minecraft:diamond_sword",
            "minecraft:netherite_sword",
            "diamond_sword",
        ] {
            assert!(is_sword(key), "{key}");
        }
        assert!(!is_sword("minecraft:diamond_axe"));
        assert!(!is_sword("custom:diamond_sword"));
    }
}
