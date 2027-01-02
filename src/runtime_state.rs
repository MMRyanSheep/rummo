//! Centralized lifecycle manifest for all runtime trackers and stateful services.
//!
//! Keeping initialization, periodic cleanup scheduling, player-disconnect cleanup,
//! and plugin-unload teardown in one module makes it easy to audit that every
//! runtime state holder cleans up after itself across all lifecycle events.

use std::sync::Arc;

use pumpkin_plugin_api::{Context, Player, Result};

use crate::abilities::active_ability_manager;
use crate::abilities::cooldown_manager::CooldownManager;
use crate::abilities::woodcutting::tree_feller;
use crate::events::player_index;
use crate::settings::SettingsManager;
use crate::skills::alchemy::stand_tracker;
use crate::skills::archery::shot_tracker as archery_shot_tracker;
use crate::skills::crossbows::shot_tracker as crossbows_shot_tracker;
use crate::skills::herbalism;
use crate::skills::mining;
use crate::skills::placed_block_tracker;
use crate::skills::skill_manager::{ChildSkillType, SkillManager, SkillType, player_uuid};
use crate::skills::smelting::furnace_tracker;
use crate::skills::swords::rupture_manager;
use crate::state::PluginState;
use crate::ui::bossbar_scheduler;

/// Declarative lifecycle hooks for a process-global runtime tracker.
///
/// Every static tracker lives in [`TRACKERS`] so its repeating cleanup task,
/// per-player disconnect cleanup, and plugin-unload reset stay adjacent and
/// auditable in one place.
struct TrackerLifecycle {
    schedule_cleanup: Option<fn()>,
    on_player_leave: Option<fn(&Player, i32, u128)>,
    on_unload: fn(),
}

const TRACKERS: &[TrackerLifecycle] = &[
    TrackerLifecycle {
        schedule_cleanup: None,
        on_player_leave: Some(|_, entity_id, uuid| player_index::untrack_ids(entity_id, uuid)),
        on_unload: player_index::clear,
    },
    TrackerLifecycle {
        schedule_cleanup: Some(archery_shot_tracker::schedule_cleanup),
        on_player_leave: Some(|_, _, uuid| archery_shot_tracker::clear_player_uuid(uuid)),
        on_unload: archery_shot_tracker::clear,
    },
    TrackerLifecycle {
        schedule_cleanup: Some(crossbows_shot_tracker::schedule_cleanup),
        on_player_leave: Some(|_, _, uuid| crossbows_shot_tracker::clear_player_uuid(uuid)),
        on_unload: crossbows_shot_tracker::clear,
    },
    TrackerLifecycle {
        schedule_cleanup: Some(stand_tracker::schedule_cleanup),
        on_player_leave: Some(|_, _, uuid| stand_tracker::clear_open_uuid(uuid)),
        on_unload: stand_tracker::clear,
    },
    TrackerLifecycle {
        schedule_cleanup: Some(furnace_tracker::schedule_cleanup),
        on_player_leave: Some(|_, _, uuid| {
            furnace_tracker::clear_open_uuid(uuid);
            furnace_tracker::clear_pending_extract_uuid(uuid);
        }),
        on_unload: furnace_tracker::clear,
    },
    TrackerLifecycle {
        schedule_cleanup: None,
        on_player_leave: Some(|player, _, uuid| {
            active_ability_manager::on_player_leave_uuid(player, uuid);
        }),
        on_unload: active_ability_manager::clear,
    },
    TrackerLifecycle {
        schedule_cleanup: Some(CooldownManager::schedule_cleanup),
        // Cooldowns intentionally survive reconnects and expire on schedule.
        on_player_leave: None,
        on_unload: CooldownManager::clear,
    },
    TrackerLifecycle {
        // Rupture schedules its 1-tick task on demand when bleeding starts.
        schedule_cleanup: None,
        // Offline players' bleed timers continue to tick down without dealing damage.
        on_player_leave: None,
        on_unload: rupture_manager::clear,
    },
    TrackerLifecycle {
        schedule_cleanup: None,
        on_player_leave: None,
        on_unload: tree_feller::clear,
    },
    TrackerLifecycle {
        schedule_cleanup: Some(placed_block_tracker::schedule_cleanup),
        on_player_leave: None,
        on_unload: placed_block_tracker::clear,
    },
    TrackerLifecycle {
        schedule_cleanup: None,
        on_player_leave: None,
        on_unload: herbalism::clear,
    },
];

/// Initializes lookup tables, runtime trackers, persistent managers, and online player indices.
pub(crate) fn initialize(context: &Context, state: &Arc<PluginState>) -> Result<()> {
    tree_feller::initialize()?;
    mining::initialize()?;
    herbalism::initialize(&state.block_experience)?;
    placed_block_tracker::initialize(
        mining::tracked_ores()
            .iter()
            .copied()
            .chain(state.block_experience.iter_excavation().map(|(id, _)| id))
            .chain(state.excavation.referenced_blocks())
            .map(str::to_owned),
    );
    SkillManager::initialize(context, Arc::clone(&state.boss_bars))?;
    SettingsManager::initialize(context)?;
    {
        let state = Arc::clone(state);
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
    player_index::initialize(context);
    Ok(())
}

/// Starts periodic cleanup tasks for every registered tracker and arms the bossbar scheduler.
pub(crate) fn schedule_cleanup(context: &Context, state: &PluginState) {
    for tracker in TRACKERS {
        if let Some(schedule) = tracker.schedule_cleanup {
            schedule();
        }
    }
    bossbar_scheduler::register(context, &state.boss_bars);
}

/// Cleans up per-player transient state, open UI sessions, bossbars, and cached storage entries
/// when a player disconnects.
pub(crate) async fn on_player_leave(state: &PluginState, player: &Player) {
    let uuid = player_uuid(player);
    let entity_id = player.as_entity().get_id() as i32;
    for tracker in TRACKERS {
        if let Some(on_leave) = tracker.on_player_leave {
            on_leave(player, entity_id, uuid);
        }
    }
    state
        .forging_sessions
        .on_player_leave_uuid(player, uuid)
        .await;
    state
        .salvage_sessions
        .on_player_leave_uuid(player, uuid)
        .await;
    state.boss_bars.remove_player_uuid(uuid).await;
    SettingsManager::on_player_leave_uuid(uuid);
    SkillManager::on_player_leave_uuid(uuid);
}

/// Clears all global trackers, cancels repeating tasks, and flushes/shuts down persistent services.
///
/// `SkillManager::shutdown` flushes skill storage before shutting down `boss_bars` and
/// `bossbar_scheduler`, so storage persistence completes before awaiting UI cleanup.
pub(crate) async fn on_unload() -> Result<()> {
    for tracker in TRACKERS {
        (tracker.on_unload)();
    }
    let settings_shutdown = SettingsManager::shutdown();
    let skill_shutdown = SkillManager::shutdown().await;
    settings_shutdown?;
    skill_shutdown?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::TRACKERS;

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
    fn every_tracker_cleanup_is_registered_in_runtime_state() {
        let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let runtime_state_path = src_dir.join("runtime_state.rs");
        let mut files = Vec::new();
        collect_rs_files(&src_dir, &mut files);

        let mut cleanup_defs = Vec::new();
        for path in files {
            if path == runtime_state_path {
                continue;
            }
            let source = fs::read_to_string(&path).unwrap();
            let code = production_code(&source);
            let mut offset = 0;
            while let Some(found) = code[offset..].find("::schedule_cleanup(") {
                let start = offset + found;
                let prefix = code[..start].trim_end();
                assert!(
                    prefix.ends_with("runtime_state"),
                    "Only src/runtime_state.rs should call tracker `::schedule_cleanup(` directly; found in {}",
                    path.display()
                );
                offset = start + "::schedule_cleanup(".len();
            }
            if code.contains("pub(crate) fn schedule_cleanup(") {
                cleanup_defs.push(path);
            }
        }

        let registered_cleanups = TRACKERS
            .iter()
            .filter(|tracker| tracker.schedule_cleanup.is_some())
            .count();
        assert_eq!(
            registered_cleanups,
            cleanup_defs.len(),
            "TRACKERS.schedule_cleanup count ({registered_cleanups}) does not match tracker definitions ({cleanup_defs:?})"
        );
    }
}
