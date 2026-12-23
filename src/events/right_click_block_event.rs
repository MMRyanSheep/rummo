use std::sync::Arc;

use pumpkin_plugin_api::common::{GameMode, Hand};
use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, PlayerInteractEvent};
use pumpkin_plugin_api::events_wit::InteractAction;
use pumpkin_plugin_api::wit::pumpkin::plugin::sounds::SoundCategory;
use pumpkin_plugin_api::world::BlockFlags;
use pumpkin_plugin_api::{Context, Server};

use crate::abilities::ability_manager::AbilityId;
use crate::abilities::active_ability_manager;
use crate::abilities::unarmed::block_cracker;
use crate::skills::forging::{ChestWindowTemplate, ForgingSessions};
use crate::skills::herbalism::{self, config::HerbalismConfig};
use crate::skills::salvage::{SalvageSessions, SalvageWindowTemplate};
use crate::skills::skill_manager::player_uuid;
use crate::vanilla_key;

// Played by name: Pumpkin's host traps on every `play_sound` enum value.
const CRACK_SOUND: &str = "minecraft:block.sniffer_egg.crack";
/// Matches the defaults of `/playsound`.
const CRACK_VOLUME: f32 = 1.0;
const CRACK_PITCH: f32 = 1.0;

pub(crate) fn register(
    context: &Context,
    forging_window: Arc<ChestWindowTemplate>,
    forging_sessions: Arc<ForgingSessions>,
    salvage_window: Arc<SalvageWindowTemplate>,
    salvage_sessions: Arc<SalvageSessions>,
    herbalism_config: Arc<HerbalismConfig>,
) {
    context.register_event_handler(
        RightClickBlock {
            forging_window,
            forging_sessions,
            salvage_window,
            salvage_sessions,
            herbalism_config,
        },
        EventPriority::Normal,
        true,
    );
}

struct RightClickBlock {
    forging_window: Arc<ChestWindowTemplate>,
    forging_sessions: Arc<ForgingSessions>,
    salvage_window: Arc<SalvageWindowTemplate>,
    salvage_sessions: Arc<SalvageSessions>,
    herbalism_config: Arc<HerbalismConfig>,
}

impl EventHandler<PlayerInteractEvent> for RightClickBlock {
    async fn handle(&self, server: Server, event: EventRef<'_, PlayerInteractEvent>) {
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.cancelled || data.action != InteractAction::RightClickBlock {
            return;
        }
        if vanilla_key(&data.block) == Some("iron_block") {
            self.forging_window
                .open(&server, &data.player, &self.forging_sessions)
                .await;
            data.cancelled = true;
            if let Err(error) = event.set(data) {
                tracing::error!(%error, "Failed to cancel iron block interaction");
            }
            return;
        }
        if vanilla_key(&data.block) == Some("gold_block") {
            self.salvage_window
                .open(&server, &data.player, &self.salvage_sessions)
                .await;
            data.cancelled = true;
            if let Err(error) = event.set(data) {
                tracing::error!(%error, "Failed to cancel gold block interaction");
            }
            return;
        }
        let Some(position) = data.clicked_pos else {
            return;
        };
        if herbalism::green_thumb::try_convert_block(
            &server,
            &data.player,
            data.hand,
            position,
            &data.block,
            &self.herbalism_config.green_thumb,
        )
        .await
        {
            data.cancelled = true;
            if let Err(error) = event.set(data) {
                tracing::error!(%error, "Failed to cancel Green Thumb block interaction");
            }
            return;
        }
        if herbalism::shroom_thumb::try_convert_mycelium(
            &server,
            &data.player,
            data.hand,
            position,
            &data.block,
            &self.herbalism_config.shroom_thumb,
        )
        .await
        {
            data.cancelled = true;
            if let Err(error) = event.set(data) {
                tracing::error!(%error, "Failed to cancel Shroom Thumb block interaction");
            }
            return;
        }
        let Some(cracked) = block_cracker::cracked_variant(&data.block) else {
            return;
        };
        let player = &data.player;
        if !active_ability_manager::is_active(player_uuid(player), AbilityId::Berserk)
            || !player.as_entity().is_sneaking()
            || !matches!(
                player.get_gamemode(),
                GameMode::Survival | GameMode::Creative
            )
        {
            return;
        }
        if let Some(stack) = player.get_item_in_hand(Hand::Right)
            && vanilla_key(&stack.get_registry_key().await) != Some("air")
        {
            return;
        }
        let flags = BlockFlags::NOTIFY_NEIGHBORS | BlockFlags::NOTIFY_LISTENERS;
        let world = player.get_world();
        if !world
            .set_block_by_name(position, cracked.to_owned(), flags)
            .await
        {
            tracing::error!(block = cracked, "Failed to crack block");
            return;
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
    }
}
