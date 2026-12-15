use std::sync::Arc;

use pumpkin_plugin_api::common::Hand;
use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, PlayerInteractEvent};
use pumpkin_plugin_api::events_wit::InteractAction;
use pumpkin_plugin_api::{Context, IntoItemKey, Player, Server};

use crate::abilities::ability_manager::AbilityId;
use crate::abilities::ability_registry::AbilityRegistry;
use crate::abilities::active_ability_manager;
use crate::skills::axes::is_axe;
use crate::vanilla_key;

pub(crate) fn register(context: &Context, ability_registry: Arc<AbilityRegistry>) {
    context.register_event_handler(
        RightClickAir { ability_registry },
        EventPriority::Normal,
        true,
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
        let held_item = get_held_item(&data.player).await;
        if !server
            .get_player_by_uuid(data.player.get_id())
            .is_some_and(|online| online.as_entity().get_id() == data.player.as_entity().get_id())
        {
            return;
        }
        // No stack means an empty main hand.
        if let Some(ability_id) =
            held_item.map_or(Some(AbilityId::Berserk), |item| item.ability_id())
        {
            active_ability_manager::activate(&self.ability_registry, ability_id, &data.player);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HeldItemCategory {
    Mining,
    Axes,
    Unarmed,
    Other,
}

pub(crate) struct HeldItem {
    #[cfg_attr(not(test), expect(dead_code, reason = "What is this for?"))]
    pub(crate) item_id: String,
    pub(crate) category: HeldItemCategory,
}

impl HeldItem {
    fn ability_id(&self) -> Option<AbilityId> {
        match self.category {
            HeldItemCategory::Mining => Some(AbilityId::SuperBreaker),
            HeldItemCategory::Axes => Some(AbilityId::TreeFeller),
            HeldItemCategory::Unarmed => Some(AbilityId::Berserk),
            HeldItemCategory::Other => None,
        }
    }

    fn from_registry_key(key: String) -> Self {
        let category = match vanilla_key(&key) {
            Some("air") => HeldItemCategory::Unarmed,
            Some(id) if is_axe(id) => HeldItemCategory::Axes,
            Some(
                "wooden_pickaxe" | "stone_pickaxe" | "copper_pickaxe" | "iron_pickaxe"
                | "golden_pickaxe" | "diamond_pickaxe" | "netherite_pickaxe",
            ) => HeldItemCategory::Mining,
            _ => HeldItemCategory::Other,
        };
        Self {
            item_id: key.into_item_key(),
            category,
        }
    }
}

/// Returns the player's current main-hand item, if any.
pub(crate) async fn get_held_item(player: &Player) -> Option<HeldItem> {
    let stack = player.get_item_in_hand(Hand::Right)?;
    Some(HeldItem::from_registry_key(stack.get_registry_key().await))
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
