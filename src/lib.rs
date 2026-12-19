mod abilities;
mod commands;
mod config;
mod events;
mod i18n;
pub mod skills;
mod storage;
mod ui;

use std::path::Path;
use std::sync::Arc;

use pumpkin_plugin_api::permissions::FS_WRITE_DATA;
use pumpkin_plugin_api::{Context, Plugin, PluginMetadata, Result};
use tracing::info;

use abilities::ability_registry::AbilityRegistry;
use abilities::active_ability_manager;
use abilities::cooldown_manager::CooldownManager;
use abilities::woodcutting::tree_feller;
use events::{
    attact_event, block_break_event, block_drop_item_event, block_place_event, brew_event,
    brewing_start_event, entity_damage_event, inventory_click_event, inventory_close_event,
    inventory_drag_event, inventory_open_event, player_harvest_block_event, player_index,
    player_join_event, player_leave_event, right_click_air_event, right_click_block_event,
};
use skills::alchemy::{config::AlchemyConfig, stand_tracker};
use skills::block_experience::BlockExperienceConfig;
use skills::forging::{ChestWindowTemplate, ForgingSessions};
use skills::maces::config::MacesConfig;
use skills::mining::{self, MiningEffects, placed_ore_tracker};
use skills::skill_manager::SkillManager;
use skills::swords::config::SwordsConfig;
use skills::swords::rupture_manager;
use ui::{bossbar_manager::BossBarManager, bossbar_scheduler, skill_panel::SkillPanelContext};

pub use skills::skill_manager;

const AUTHORS: &str = env!("CARGO_PKG_AUTHORS");
const VERSION: &str = env!("CARGO_PKG_VERSION");

struct Rummo;

impl Plugin for Rummo {
    fn new() -> Self {
        Self
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: env!("CARGO_PKG_NAME").into(),
            version: VERSION.into(),
            authors: AUTHORS.split(':').map(str::to_owned).collect(),
            description: env!("CARGO_PKG_DESCRIPTION").into(),
            dependencies: Vec::new(),
            permissions: vec![FS_WRITE_DATA.into()],
        }
    }

    async fn on_load(&self, context: Context) -> Result<()> {
        let data_folder = context.get_data_folder();
        let directory = Path::new(&data_folder);
        let block_experience_config = Arc::new(BlockExperienceConfig::load(directory)?);
        i18n::load(directory)?;
        let mining_effects = Arc::new(MiningEffects::load(&directory.join("mining.toml"))?);
        let boss_bars = Arc::new(BossBarManager::load(&directory.join("bossbar.toml"))?);
        let ability_registry = Arc::new(AbilityRegistry::load(&directory.join("abilities.toml"))?);
        tree_feller::initialize()?;
        placed_ore_tracker::initialize()?;
        let swords_config = SwordsConfig::load(&directory.join("swords.toml"))?;
        let maces_config = MacesConfig::load(&directory.join("maces.toml"))?;
        let alchemy_config = AlchemyConfig::load(&directory.join("alchemy.toml"))?;
        let forging_window = Arc::new(ChestWindowTemplate::forging().await);
        let forging_sessions = Arc::new(ForgingSessions::default());
        let panel_context = SkillPanelContext {
            mining_effects: mining_effects.clone(),
            swords_config,
            maces_config,
            alchemy_config,
            ability_registry: ability_registry.clone(),
        };
        SkillManager::initialize(&context, boss_bars.clone())?;
        commands::register(&context, SkillManager::max_level()?, panel_context).await?;
        mining::register(mining_effects.clone())?;
        player_index::initialize(&context);
        player_join_event::register(
            &context,
            mining_effects,
            boss_bars.clone(),
            forging_sessions.clone(),
        );
        player_leave_event::register(&context, boss_bars.clone(), forging_sessions.clone());
        block_break_event::register(&context, block_experience_config.clone());
        player_harvest_block_event::register(&context, block_experience_config);
        block_place_event::register(&context);
        attact_event::register(&context, swords_config, maces_config);
        entity_damage_event::register(&context);
        block_drop_item_event::register(&context);
        right_click_air_event::register(&context, ability_registry);
        right_click_block_event::register(&context, forging_window, forging_sessions.clone());
        inventory_open_event::register(&context);
        inventory_close_event::register(&context, forging_sessions.clone());
        inventory_click_event::register(&context, forging_sessions);
        inventory_drag_event::register(&context);
        brew_event::register(&context, alchemy_config);
        brewing_start_event::register(&context, alchemy_config);
        CooldownManager::schedule_cleanup();
        placed_ore_tracker::schedule_cleanup();
        stand_tracker::schedule_cleanup();
        bossbar_scheduler::register(&context, &boss_bars);
        rupture_manager::register();
        info!("rummo loaded");
        Ok(())
    }

    async fn on_unload(&self, _context: Context) -> Result<()> {
        active_ability_manager::clear();
        player_index::clear();
        tree_feller::clear();
        placed_ore_tracker::clear();
        stand_tracker::clear();
        SkillManager::shutdown().await?;
        info!("rummo unloaded");
        Ok(())
    }
}

/// Returns the unnamespaced path for vanilla `minecraft:` keys and bare keys,
/// rejecting custom namespaces (e.g. `custom:iron_axe`).
pub(crate) fn vanilla_key(key: &str) -> Option<&str> {
    match key.split_once(':') {
        Some(("minecraft", path)) => Some(path),
        Some(_) => None,
        None => Some(key),
    }
}

pumpkin_plugin_api::register_plugin!(Rummo);
