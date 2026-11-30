use std::sync::Arc;

use pumpkin_plugin_api::common::{GameMode, Hand};
use pumpkin_plugin_api::events::{
    EventData, EventHandler, EventPriority, InteractAction, PlayerInteractEvent,
};
use pumpkin_plugin_api::wit::pumpkin::plugin::sounds::SoundCategory;
use pumpkin_plugin_api::world::BlockFlags;
use pumpkin_plugin_api::{BlockType, Context, IntoBlockKey, Item, ItemStackExt, Result, Server};

use crate::abilities::ability_manager::AbilityId;
use crate::abilities::active_ability_manager;
use crate::abilities::unarmed::block_cracker;
use crate::skills::forging::{ChestWindowTemplate, ForgingSessions};
use crate::skills::skill_manager::player_uuid;

// Played by name: Pumpkin's host traps on every `play_sound` enum value.
const CRACK_SOUND: &str = "minecraft:block.sniffer_egg.crack";
/// Matches the defaults of `/playsound`.
const CRACK_VOLUME: f32 = 1.0;
const CRACK_PITCH: f32 = 1.0;

pub(crate) fn register(
    context: &Context,
    forging_window: Arc<ChestWindowTemplate>,
    forging_sessions: Arc<ForgingSessions>,
) -> Result<()> {
    context.register_event_handler(
        RightClickBlock {
            forging_window,
            forging_sessions,
        },
        EventPriority::Normal,
        true,
    )?;
    Ok(())
}

struct RightClickBlock {
    forging_window: Arc<ChestWindowTemplate>,
    forging_sessions: Arc<ForgingSessions>,
}

impl EventHandler<PlayerInteractEvent> for RightClickBlock {
    fn handle(
        &self,
        _server: Server,
        mut data: EventData<PlayerInteractEvent>,
    ) -> EventData<PlayerInteractEvent> {
        if data.cancelled || data.action != InteractAction::RightClickBlock {
            return data;
        }
        let Some(block_type) = BlockType::from_registry_key(&data.block) else {
            return data;
        };
        if block_type == BlockType::IronBlock {
            self.forging_window
                .open(&data.player, &self.forging_sessions);
            data.cancelled = true;
            return data;
        }
        let Some(position) = data.clicked_pos else {
            return data;
        };
        let Some(cracked) = block_cracker::cracked_variant(block_type) else {
            return data;
        };
        let player = &data.player;
        if !active_ability_manager::is_active(player_uuid(player), AbilityId::Berserk)
            || !player.as_entity().is_sneaking()
            || !matches!(
                player.get_gamemode(),
                GameMode::Survival | GameMode::Creative
            )
            || player
                .get_item_in_hand(Hand::Right)
                .is_some_and(|stack| stack.get_item() != Some(Item::Air))
        {
            return data;
        }
        let flags = BlockFlags::NOTIFY_NEIGHBORS | BlockFlags::NOTIFY_LISTENERS;
        let key = cracked.into_block_key();
        let world = player.get_world();
        if !world.set_block_by_name(position, &key, flags) {
            tracing::error!(block = %key, "Failed to crack block");
            return data;
        }
        let center = (
            f64::from(position.x) + 0.5,
            f64::from(position.y) + 0.5,
            f64::from(position.z) + 0.5,
        );
        world.play_custom_sound(
            CRACK_SOUND,
            SoundCategory::Blocks,
            center,
            CRACK_VOLUME,
            CRACK_PITCH,
        );
        data
    }
}
