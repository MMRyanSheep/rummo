mod abilities;
mod async_batch;
mod commands;
mod config;
mod enchantments;
mod events;
mod fast_hash;
mod i18n;
mod settings;
pub mod skills;
mod state;
mod storage;
mod ui;

use std::path::Path;
use std::sync::Arc;

use pumpkin_plugin_api::permissions::FS_WRITE_DATA;
use pumpkin_plugin_api::{Context, Plugin, PluginMetadata, Result};
use tracing::info;

use abilities::active_ability_manager;
use abilities::cooldown_manager::CooldownManager;
use abilities::woodcutting::tree_feller;
use events::{
    block_break_event, block_drop_item_event, block_place_event, brew_event, brewing_start_event,
    entity_damage_by_entity_event, entity_damage_event, entity_shoot_bow_event, entity_tame_event,
    furnace_burn_event, furnace_extract_event, furnace_smelt_event, inventory_click_event,
    inventory_close_event, inventory_drag_event, inventory_open_event, player_exp_change_event,
    player_harvest_block_event, player_index, player_join_event, player_leave_event,
    projectile_launch_event, right_click_air_event, right_click_block_event,
};
use settings::SettingsManager;
use skills::alchemy::stand_tracker;
use skills::archery::shot_tracker as archery_shot_tracker;
use skills::crossbows::shot_tracker as crossbows_shot_tracker;
use skills::placed_block_tracker;
use skills::skill_manager::{ChildSkillType, SkillManager, SkillType, player_uuid};
use skills::smelting::furnace_tracker;
use skills::swords::rupture_manager;
use state::PluginState;
use ui::bossbar_scheduler;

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
        i18n::load(directory)?;
        let state = Arc::new(PluginState::load(directory).await?);
        tree_feller::initialize()?;
        skills::mining::initialize()?;
        skills::herbalism::initialize(&state.block_experience)?;
        placed_block_tracker::initialize(
            skills::mining::tracked_ores()
                .iter()
                .copied()
                .chain(state.block_experience.iter_excavation().map(|(id, _)| id))
                .chain(state.excavation.referenced_blocks())
                .map(str::to_owned),
        );
        enchantments::register_all(&context).await?;
        SkillManager::initialize(&context, Arc::clone(&state.boss_bars))?;
        SettingsManager::initialize(&context)?;
        commands::register(&context, SkillManager::max_level()?, Arc::clone(&state)).await?;
        {
            let state = Arc::clone(&state);
            SkillManager::set_level_change_handler(Arc::new(move |player, skill, level| {
                if skill == SkillType::Mining {
                    state.mining_effects.apply_speed_for_level(player, level);
                }
                if state.salvage_sessions.has_active()
                    && ChildSkillType::Salvage.parents().contains(&skill)
                {
                    state.salvage_sessions.schedule_refresh(player_uuid(player));
                }
            }))?;
        }
        player_index::initialize(&context);
        player_join_event::register(&context, Arc::clone(&state));
        player_leave_event::register(&context, Arc::clone(&state));
        block_break_event::register(&context, Arc::clone(&state));
        player_harvest_block_event::register(&context, Arc::clone(&state));
        block_place_event::register(&context);
        entity_damage_by_entity_event::register(&context, Arc::clone(&state));
        entity_damage_event::register(&context);
        entity_shoot_bow_event::register(&context);
        projectile_launch_event::register(&context);
        entity_tame_event::register(&context, Arc::clone(&state));
        // FIXME(pumpkin-upstream): Upstream `BlockDropItemEvent` is unfinished, so
        // features driven by this handler do not take effect in-game yet.
        block_drop_item_event::register(&context, Arc::clone(&state));
        right_click_air_event::register(&context, Arc::clone(&state));
        right_click_block_event::register(&context, Arc::clone(&state));
        inventory_open_event::register(&context);
        inventory_close_event::register(&context, Arc::clone(&state));
        inventory_click_event::register(&context, Arc::clone(&state));
        inventory_drag_event::register(&context);
        brew_event::register(&context, Arc::clone(&state));
        brewing_start_event::register(&context, Arc::clone(&state));
        furnace_burn_event::register(&context, Arc::clone(&state));
        furnace_smelt_event::register(&context, Arc::clone(&state));
        furnace_extract_event::register(&context);
        player_exp_change_event::register(&context, Arc::clone(&state));
        CooldownManager::schedule_cleanup();
        placed_block_tracker::schedule_cleanup();
        archery_shot_tracker::schedule_cleanup();
        crossbows_shot_tracker::schedule_cleanup();
        stand_tracker::schedule_cleanup();
        furnace_tracker::schedule_cleanup();
        bossbar_scheduler::register(&context, &state.boss_bars);
        rupture_manager::register();
        info!("rummo loaded");
        Ok(())
    }

    async fn on_unload(&self, _context: Context) -> Result<()> {
        active_ability_manager::clear();
        CooldownManager::clear();
        rupture_manager::clear();
        player_index::clear();
        tree_feller::clear();
        placed_block_tracker::clear();
        archery_shot_tracker::clear();
        crossbows_shot_tracker::clear();
        stand_tracker::clear();
        furnace_tracker::clear();
        skills::herbalism::clear();
        let settings_shutdown = SettingsManager::shutdown();
        let skill_shutdown = SkillManager::shutdown().await;
        settings_shutdown?;
        skill_shutdown?;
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};

    use crate::skills::skill_manager::SkillType;

    fn collect_rs_files(directory: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect_rs_files(&path, out);
            } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }

    fn production_code(source: &str) -> String {
        let before_tests = source.split("#[cfg(test)]").next().unwrap_or(source);
        before_tests
            .lines()
            .map(|line| line.split("//").next().unwrap_or(line))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn dev_profile_keeps_opt_level_2() {
        let manifest: toml::Value = toml::from_str(include_str!("../Cargo.toml")).unwrap();
        for package in ["rummo", "pumpkin-plugin-api"] {
            let opt_level = manifest
                .get("profile")
                .and_then(|v| v.get("dev"))
                .and_then(|v| v.get("package"))
                .and_then(|v| v.get(package))
                .and_then(|v| v.get("opt-level"))
                .and_then(toml::Value::as_integer);
            assert_eq!(
                opt_level,
                Some(2),
                "[profile.dev.package.{package}] must stay at opt-level = 2; Pumpkin cannot load unoptimized Wasm builds"
            );
        }
    }

    #[test]
    fn persisted_skill_ids_remain_backwards_compatible() {
        // Existing skill IDs are persisted keys in skills.redb and must never be renamed or reused.
        let persisted = [
            (SkillType::Mining, "mining"),
            (SkillType::Axes, "axes"),
            (SkillType::Unarmed, "unarmed"),
            (SkillType::Swords, "swords"),
            (SkillType::Maces, "maces"),
            (SkillType::Spears, "spears"),
            (SkillType::Forging, "forging"),
            (SkillType::Acrobatics, "acrobatics"),
            (SkillType::Woodcutting, "woodcutting"),
            (SkillType::Herbalism, "herbalism"),
            (SkillType::Alchemy, "alchemy"),
            (SkillType::Excavation, "excavation"),
            (SkillType::Taming, "taming"),
            (SkillType::Archery, "archery"),
            (SkillType::Crossbows, "crossbows"),
            (SkillType::Tridents, "tridents"),
        ];
        for (skill, expected_id) in persisted {
            assert_eq!(skill.id(), expected_id);
            assert_eq!(SkillType::from_id(expected_id), Some(skill));
        }
    }

    #[test]
    fn event_handlers_live_in_single_type_files() {
        let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let events_dir = src_dir.join("events");
        let mut files = Vec::new();
        collect_rs_files(&src_dir, &mut files);

        for path in files {
            let source = fs::read_to_string(&path).unwrap();
            let code = production_code(&source);
            let mut event_types = BTreeSet::new();
            let mut rest = code.as_str();
            while let Some(index) = rest.find("impl EventHandler<") {
                rest = &rest[index + "impl EventHandler<".len()..];
                if let Some(end) = rest.find('>') {
                    let event_type = rest[..end].trim().to_owned();
                    event_types.insert(event_type);
                    rest = &rest[end + 1..];
                }
            }
            if event_types.is_empty() {
                continue;
            }
            assert!(
                path.starts_with(&events_dir),
                "EventHandler implementation in {} must live under src/events/",
                path.display()
            );
            assert_eq!(
                event_types.len(),
                1,
                "{} implements EventHandler for multiple event types ({event_types:?}); keep one Pumpkin event type per file under src/events/",
                path.display()
            );
        }
    }

    #[test]
    fn only_mutex_locks_use_expect() {
        let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        collect_rs_files(&src_dir, &mut files);

        for path in files {
            let source = fs::read_to_string(&path).unwrap();
            let code = production_code(&source);
            let mut offset = 0;
            while let Some(found) = code[offset..].find(".expect(") {
                let start = offset + found;
                let prefix = code[..start].trim_end();
                assert!(
                    prefix.ends_with(".lock()"),
                    "Non-lock `.expect(` in {}: only `Mutex::lock().expect(\"<name> lock\")` is allowed in production code",
                    path.display()
                );
                offset = start + ".expect(".len();
            }
        }
    }
}
