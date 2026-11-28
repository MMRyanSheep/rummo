use pumpkin_plugin_api::BlockType;

/// The block that cracking turns `block` into, if it can be cracked.
pub(crate) fn cracked_variant(block: BlockType) -> Option<BlockType> {
    match block {
        BlockType::StoneBricks => Some(BlockType::CrackedStoneBricks),
        BlockType::InfestedStoneBricks => Some(BlockType::InfestedCrackedStoneBricks),
        BlockType::DeepslateBricks => Some(BlockType::CrackedDeepslateBricks),
        BlockType::DeepslateTiles => Some(BlockType::CrackedDeepslateTiles),
        BlockType::PolishedBlackstoneBricks => Some(BlockType::CrackedPolishedBlackstoneBricks),
        BlockType::NetherBricks => Some(BlockType::CrackedNetherBricks),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cracks_only_the_listed_blocks() {
        for (block, cracked) in [
            ("stone_bricks", "cracked_stone_bricks"),
            ("infested_stone_bricks", "infested_cracked_stone_bricks"),
            ("deepslate_bricks", "cracked_deepslate_bricks"),
            ("deepslate_tiles", "cracked_deepslate_tiles"),
            (
                "polished_blackstone_bricks",
                "cracked_polished_blackstone_bricks",
            ),
            ("nether_bricks", "cracked_nether_bricks"),
        ] {
            let block = BlockType::from_registry_key(block).unwrap();
            assert_eq!(
                cracked_variant(block),
                BlockType::from_registry_key(cracked)
            );
        }
        for block in [
            BlockType::Stone,
            BlockType::CrackedStoneBricks,
            BlockType::StoneBrickStairs,
        ] {
            assert_eq!(cracked_variant(block), None);
        }
    }
}
