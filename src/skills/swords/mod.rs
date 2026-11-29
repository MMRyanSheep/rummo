pub(crate) mod config;
pub(crate) mod counter;
pub(crate) mod effects;
pub(crate) mod rupture_manager;

use pumpkin_plugin_api::Item;

pub(crate) fn is_sword(item: Item) -> bool {
    matches!(
        item,
        Item::WoodenSword
            | Item::StoneSword
            | Item::CopperSword
            | Item::IronSword
            | Item::GoldenSword
            | Item::DiamondSword
            | Item::NetheriteSword
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_vanilla_swords() {
        for item in [
            Item::WoodenSword,
            Item::StoneSword,
            Item::CopperSword,
            Item::IronSword,
            Item::GoldenSword,
            Item::DiamondSword,
            Item::NetheriteSword,
        ] {
            assert!(is_sword(item));
        }
        assert!(!is_sword(Item::DiamondAxe));
    }
}
