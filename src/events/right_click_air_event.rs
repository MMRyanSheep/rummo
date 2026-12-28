use std::sync::Arc;

#[cfg(test)]
use pumpkin_plugin_api::IntoItemKey;
use pumpkin_plugin_api::common::Hand;
use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, PlayerInteractEvent};
use pumpkin_plugin_api::events_wit::InteractAction;
use pumpkin_plugin_api::{Context, Server};

use crate::abilities::ability_manager::AbilityId;
use crate::abilities::ability_registry::AbilityRegistry;
use crate::abilities::active_ability_manager;
use crate::abilities::herbalism::green_terra::is_hoe;
use crate::skills::axes::is_axe;
use crate::skills::excavation::is_shovel;
use crate::vanilla_key;

pub(crate) fn register(context: &Context, ability_registry: Arc<AbilityRegistry>) {
    context.register_event_handler(
        RightClickAir { ability_registry },
        EventPriority::Normal,
        false,
    );
}
struct RightClickAir {
    ability_registry: Arc<AbilityRegistry>,
}

impl EventHandler<PlayerInteractEvent> for RightClickAir {
    async fn handle(&self, server: Server, event: EventRef<'_, PlayerInteractEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled || data.action != InteractAction::RightClickAir {
            return;
        }
        // Check held item first; only revalidate the player session if we actually suspended on `.await`.
        let ability_id = match data.player.get_item_in_hand(Hand::Right) {
            None => AbilityId::Berserk,
            Some(stack) => {
                let key = stack.get_registry_key().await;
                let Some(ability_id) = ability_for_registry_key(&key) else {
                    return;
                };
                if !server
                    .get_player_by_uuid(data.player.get_id())
                    .is_some_and(|online| {
                        online.as_entity().get_id() == data.player.as_entity().get_id()
                    })
                {
                    return;
                }
                ability_id
            }
        };
        active_ability_manager::activate(&self.ability_registry, ability_id, &data.player);
    }
}

fn category_for_registry_key(key: &str) -> HeldItemCategory {
    match vanilla_key(key) {
        Some("air") => HeldItemCategory::Unarmed,
        Some(id) if is_axe(id) => HeldItemCategory::Axes,
        Some(id) if is_hoe(id) => HeldItemCategory::Herbalism,
        Some(id) if is_shovel(id) => HeldItemCategory::Excavation,
        Some(
            "wooden_pickaxe" | "stone_pickaxe" | "copper_pickaxe" | "iron_pickaxe"
            | "golden_pickaxe" | "diamond_pickaxe" | "netherite_pickaxe",
        ) => HeldItemCategory::Mining,
        _ => HeldItemCategory::Other,
    }
}

fn ability_for_registry_key(key: &str) -> Option<AbilityId> {
    match category_for_registry_key(key) {
        HeldItemCategory::Mining => Some(AbilityId::SuperBreaker),
        HeldItemCategory::Axes => Some(AbilityId::TreeFeller),
        HeldItemCategory::Herbalism => Some(AbilityId::GreenTerra),
        HeldItemCategory::Excavation => Some(AbilityId::GigaDrillBreaker),
        HeldItemCategory::Unarmed => Some(AbilityId::Berserk),
        HeldItemCategory::Other => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HeldItemCategory {
    Mining,
    Axes,
    Herbalism,
    Excavation,
    Unarmed,
    Other,
}

#[cfg(test)]
pub(crate) struct HeldItem {
    pub(crate) item_id: String,
    pub(crate) category: HeldItemCategory,
}

#[cfg(test)]
impl HeldItem {
    fn ability_id(&self) -> Option<AbilityId> {
        match self.category {
            HeldItemCategory::Mining => Some(AbilityId::SuperBreaker),
            HeldItemCategory::Axes => Some(AbilityId::TreeFeller),
            HeldItemCategory::Herbalism => Some(AbilityId::GreenTerra),
            HeldItemCategory::Excavation => Some(AbilityId::GigaDrillBreaker),
            HeldItemCategory::Unarmed => Some(AbilityId::Berserk),
            HeldItemCategory::Other => None,
        }
    }

    fn from_registry_key(key: String) -> Self {
        let category = category_for_registry_key(&key);
        Self {
            item_id: key.into_item_key(),
            category,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_vanilla_pickaxes_to_super_breaker() {
        for key in [
            "minecraft:wooden_pickaxe",
            "minecraft:stone_pickaxe",
            "minecraft:copper_pickaxe",
            "minecraft:iron_pickaxe",
            "minecraft:golden_pickaxe",
            "minecraft:diamond_pickaxe",
            "minecraft:netherite_pickaxe",
        ] {
            let held = HeldItem::from_registry_key(key.into());
            assert_eq!(held.ability_id(), Some(AbilityId::SuperBreaker));
        }

        for key in ["minecraft:diamond_sword", "minecraft:stone"] {
            let held = HeldItem::from_registry_key(key.into());
            assert_eq!(held.ability_id(), None);
        }
    }

    #[test]
    fn maps_all_vanilla_axes_to_tree_feller() {
        for key in [
            "minecraft:wooden_axe",
            "minecraft:stone_axe",
            "minecraft:copper_axe",
            "minecraft:iron_axe",
            "minecraft:golden_axe",
            "minecraft:diamond_axe",
            "minecraft:netherite_axe",
        ] {
            let held = HeldItem::from_registry_key(key.into());
            assert_eq!(held.ability_id(), Some(AbilityId::TreeFeller));
        }

        let custom = HeldItem::from_registry_key("custom:iron_axe".into());
        assert_eq!(custom.ability_id(), None);
    }

    #[test]
    fn maps_all_vanilla_hoes_to_green_terra() {
        for key in [
            "minecraft:wooden_hoe",
            "minecraft:stone_hoe",
            "minecraft:copper_hoe",
            "minecraft:iron_hoe",
            "minecraft:golden_hoe",
            "minecraft:diamond_hoe",
            "minecraft:netherite_hoe",
        ] {
            let held = HeldItem::from_registry_key(key.into());
            assert_eq!(held.ability_id(), Some(AbilityId::GreenTerra));
        }

        let custom = HeldItem::from_registry_key("custom:diamond_hoe".into());
        assert_eq!(custom.ability_id(), None);
    }

    #[test]
    fn maps_all_vanilla_shovels_to_giga_drill_breaker() {
        for key in [
            "minecraft:wooden_shovel",
            "minecraft:stone_shovel",
            "minecraft:copper_shovel",
            "minecraft:iron_shovel",
            "minecraft:golden_shovel",
            "minecraft:diamond_shovel",
            "minecraft:netherite_shovel",
        ] {
            let held = HeldItem::from_registry_key(key.into());
            assert_eq!(held.ability_id(), Some(AbilityId::GigaDrillBreaker));
        }

        let custom = HeldItem::from_registry_key("custom:diamond_shovel".into());
        assert_eq!(custom.ability_id(), None);
    }

    #[test]
    fn maps_only_air_to_berserk() {
        let held = HeldItem::from_registry_key("minecraft:air".into());
        assert_eq!(held.ability_id(), Some(AbilityId::Berserk));
        let held = HeldItem::from_registry_key("custom:glove".into());
        assert_eq!(held.ability_id(), None);
    }

    #[test]
    fn classifies_held_items_and_preserves_their_ids() {
        for (key, id, category) in [
            (
                "diamond_pickaxe",
                "minecraft:diamond_pickaxe",
                HeldItemCategory::Mining,
            ),
            (
                "minecraft:copper_pickaxe",
                "minecraft:copper_pickaxe",
                HeldItemCategory::Mining,
            ),
            (
                "minecraft:iron_axe",
                "minecraft:iron_axe",
                HeldItemCategory::Axes,
            ),
            ("stone", "minecraft:stone", HeldItemCategory::Other),
            (
                "custom:iron_axe",
                "custom:iron_axe",
                HeldItemCategory::Other,
            ),
        ] {
            let held = HeldItem::from_registry_key(key.into());
            assert_eq!(held.item_id, id);
            assert_eq!(held.category, category);
        }
    }
}
