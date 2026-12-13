use crate::vanilla_key;

/// The block registry key that cracking turns `block` into, if it can be cracked.
pub(crate) fn cracked_variant(block: &str) -> Option<&'static str> {
    match vanilla_key(block)? {
        "stone_bricks" => Some("minecraft:cracked_stone_bricks"),
        "infested_stone_bricks" => Some("minecraft:infested_cracked_stone_bricks"),
        "deepslate_bricks" => Some("minecraft:cracked_deepslate_bricks"),
        "deepslate_tiles" => Some("minecraft:cracked_deepslate_tiles"),
        "polished_blackstone_bricks" => Some("minecraft:cracked_polished_blackstone_bricks"),
        "nether_bricks" => Some("minecraft:cracked_nether_bricks"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cracks_only_the_listed_blocks() {
        for (block, cracked) in [
            ("stone_bricks", "minecraft:cracked_stone_bricks"),
            (
                "minecraft:infested_stone_bricks",
                "minecraft:infested_cracked_stone_bricks",
            ),
            ("deepslate_bricks", "minecraft:cracked_deepslate_bricks"),
            ("deepslate_tiles", "minecraft:cracked_deepslate_tiles"),
            (
                "polished_blackstone_bricks",
                "minecraft:cracked_polished_blackstone_bricks",
            ),
            ("nether_bricks", "minecraft:cracked_nether_bricks"),
        ] {
            assert_eq!(cracked_variant(block), Some(cracked));
        }
        for block in [
            "minecraft:stone",
            "minecraft:cracked_stone_bricks",
            "minecraft:stone_brick_stairs",
            "custom:stone_bricks",
        ] {
            assert_eq!(cracked_variant(block), None);
        }
    }
}
