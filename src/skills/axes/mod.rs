pub(crate) mod armor;
pub(crate) mod effects;

use crate::vanilla_key;

pub(crate) fn is_axe(key: &str) -> bool {
    matches!(
        vanilla_key(key),
        Some(
            "wooden_axe"
                | "stone_axe"
                | "copper_axe"
                | "iron_axe"
                | "golden_axe"
                | "diamond_axe"
                | "netherite_axe"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_vanilla_axes() {
        for key in [
            "minecraft:wooden_axe",
            "minecraft:stone_axe",
            "minecraft:copper_axe",
            "minecraft:iron_axe",
            "minecraft:golden_axe",
            "minecraft:diamond_axe",
            "minecraft:netherite_axe",
            "iron_axe",
        ] {
            assert!(is_axe(key), "{key}");
        }
        assert!(!is_axe("minecraft:diamond_pickaxe"));
        assert!(!is_axe("minecraft:diamond_sword"));
        assert!(!is_axe("custom:iron_axe"));
    }
}
