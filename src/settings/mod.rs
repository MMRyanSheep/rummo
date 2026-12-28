mod storage;

use std::path::Path;
use std::sync::{Arc, Mutex};

use pumpkin_plugin_api::{Context, Result};

use crate::fast_hash::{FxHashMap, FxHashSet};
use crate::skills::skill_manager::player_uuid;

use self::storage::SettingsStorage;

static MANAGER: Mutex<Option<Arc<SettingsManager>>> = Mutex::new(None);

const BOOL_OPTIONS: &[SettingValue] = &[SettingValue::Bool(true), SettingValue::Bool(false)];

/// All player-configurable settings supported by `/rummo settings`.
///
/// To add a new setting:
/// 1. Add a variant here, update `COUNT` and `ALL`, and implement its metadata methods.
/// 2. Add its description key to `config/lang/en_us.toml` and `config/lang/zh_cn.toml`.
/// 3. Handle any live runtime side effect in `commands.rs` (exhaustive match).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
pub(crate) enum SettingId {
    ShowBossBar = 0,
}

impl SettingId {
    pub(crate) const COUNT: usize = 1;
    pub(crate) const ALL: [Self; Self::COUNT] = [Self::ShowBossBar];

    #[inline]
    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    /// Stable identifier used in `/rummo settings <id>` and persisted in `player_settings.redb`.
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::ShowBossBar => "showBossBar",
        }
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        match id {
            "showBossBar" => Some(Self::ShowBossBar),
            _ => None,
        }
    }

    pub(crate) const fn description_key(self) -> &'static str {
        match self {
            Self::ShowBossBar => "settings.show_boss_bar.description",
        }
    }

    pub(crate) const fn value_kind(self) -> SettingValueKind {
        match self {
            Self::ShowBossBar => SettingValueKind::Bool,
        }
    }

    pub(crate) const fn default_value(self) -> SettingValue {
        match self {
            Self::ShowBossBar => SettingValue::Bool(true),
        }
    }
}

/// Describes the allowed value domain of a setting so CLI parsing, persistence, and clickable UI
/// options stay driven by setting metadata.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SettingValueKind {
    Bool,
}

impl SettingValueKind {
    pub(crate) const fn clickable_options(self) -> &'static [SettingValue] {
        match self {
            Self::Bool => BOOL_OPTIONS,
        }
    }

    pub(crate) const fn usage_syntax(self) -> &'static str {
        match self {
            Self::Bool => "<true|false>",
        }
    }

    pub(crate) fn parse(self, raw: &str) -> Option<SettingValue> {
        match self {
            Self::Bool => match raw {
                "true" => Some(SettingValue::Bool(true)),
                "false" => Some(SettingValue::Bool(false)),
                _ => None,
            },
        }
    }
}

/// Typed runtime value for a player setting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SettingValue {
    Bool(bool),
}

impl SettingValue {
    pub(crate) const fn as_bool(self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(value),
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Bool(true) => "true",
            Self::Bool(false) => "false",
        }
    }

    pub(crate) const fn matches_kind(self, kind: SettingValueKind) -> bool {
        matches!((self, kind), (Self::Bool(_), SettingValueKind::Bool))
    }
}

/// Snapshot of every setting for a single player.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PlayerSettings {
    values: [SettingValue; SettingId::COUNT],
}

impl Default for PlayerSettings {
    fn default() -> Self {
        let mut values = [SettingValue::Bool(false); SettingId::COUNT];
        let mut index = 0;
        while index < SettingId::COUNT {
            values[index] = SettingId::ALL[index].default_value();
            index += 1;
        }
        Self { values }
    }
}

impl PlayerSettings {
    #[inline]
    pub(crate) fn get(&self, setting: SettingId) -> SettingValue {
        self.values[setting.index()]
    }

    #[inline]
    pub(crate) fn get_bool(&self, setting: SettingId) -> bool {
        self.get(setting)
            .as_bool()
            .unwrap_or_else(|| setting.default_value().as_bool().unwrap_or(false))
    }

    #[inline]
    pub(crate) fn show_boss_bar(&self) -> bool {
        self.get_bool(SettingId::ShowBossBar)
    }

    pub(crate) fn set(&mut self, setting: SettingId, value: SettingValue) -> Result<bool> {
        if !value.matches_kind(setting.value_kind()) {
            return Err(format!(
                "Value {:?} does not match setting {}",
                value,
                setting.id()
            ));
        }
        let slot = &mut self.values[setting.index()];
        let changed = *slot != value;
        *slot = value;
        Ok(changed)
    }
}

#[derive(Default)]
struct SettingsCache {
    players: FxHashMap<u128, PlayerSettings>,
    online: FxHashSet<u128>,
}

impl SettingsCache {
    fn mark_online(&mut self, uuid: u128) -> Option<PlayerSettings> {
        self.online.insert(uuid);
        self.players.get(&uuid).copied()
    }

    fn finish_load(&mut self, uuid: u128, loaded: PlayerSettings) -> PlayerSettings {
        if let Some(&existing) = self.players.get(&uuid) {
            return existing;
        }
        if self.online.contains(&uuid) {
            self.players.insert(uuid, loaded);
        }
        loaded
    }

    fn mark_offline(&mut self, uuid: u128) {
        self.online.remove(&uuid);
        self.players.remove(&uuid);
    }

    fn get_loaded(&self, uuid: u128) -> Option<PlayerSettings> {
        self.players.get(&uuid).copied()
    }

    fn apply_update(&mut self, uuid: u128, setting: SettingId, value: SettingValue) {
        if let Some(settings) = self.players.get_mut(&uuid) {
            let _ = settings.set(setting, value);
        }
    }
}

pub(crate) struct SettingsManager {
    storage: SettingsStorage,
    cache: Mutex<SettingsCache>,
}

impl SettingsManager {
    pub(crate) fn initialize(context: &Context) -> Result<()> {
        let data_folder = context.get_data_folder();
        let directory = Path::new(&data_folder);
        let manager = Arc::new(Self::open(directory)?);
        for player in context.get_server().get_all_players() {
            manager.player_joined(player_uuid(&player))?;
        }
        *MANAGER.lock().expect("settings manager lock") = Some(manager);
        Ok(())
    }

    pub(crate) fn shutdown() -> Result<()> {
        let _ = MANAGER.lock().expect("settings manager lock").take();
        Ok(())
    }

    pub(crate) fn on_player_join_uuid(uuid: u128) -> Result<PlayerSettings> {
        get_manager()?.player_joined(uuid)
    }

    pub(crate) fn on_player_leave_uuid(uuid: u128) {
        let Ok(manager) = get_manager() else {
            return;
        };
        manager.player_left(uuid);
    }

    pub(crate) fn get_all_for_uuid(uuid: u128) -> Result<PlayerSettings> {
        get_manager()?.all(uuid)
    }

    pub(crate) fn get_for_uuid(uuid: u128, setting: SettingId) -> Result<SettingValue> {
        Ok(Self::get_all_for_uuid(uuid)?.get(setting))
    }

    pub(crate) fn get_bool_for_uuid(uuid: u128, setting: SettingId) -> bool {
        match Self::get_all_for_uuid(uuid) {
            Ok(settings) => settings.get_bool(setting),
            Err(error) => {
                tracing::error!(%error, setting = setting.id(), "Failed to read player setting");
                setting.default_value().as_bool().unwrap_or(false)
            }
        }
    }

    pub(crate) fn set_for_uuid(
        uuid: u128,
        setting: SettingId,
        value: SettingValue,
    ) -> Result<SettingValue> {
        get_manager()?.set(uuid, setting, value)
    }

    pub(crate) fn open(directory: &Path) -> Result<Self> {
        let storage = SettingsStorage::open(directory)?;
        Ok(Self {
            storage,
            cache: Mutex::default(),
        })
    }

    pub(crate) fn player_joined(&self, uuid: u128) -> Result<PlayerSettings> {
        if let Some(settings) = self
            .cache
            .lock()
            .expect("settings cache lock")
            .mark_online(uuid)
        {
            return Ok(settings);
        }
        // Filesystem reads can yield to the host while the cache remains accessible.
        let loaded = self.storage.load_player(uuid)?;
        Ok(self
            .cache
            .lock()
            .expect("settings cache lock")
            .finish_load(uuid, loaded))
    }

    pub(crate) fn player_left(&self, uuid: u128) {
        self.cache
            .lock()
            .expect("settings cache lock")
            .mark_offline(uuid);
    }

    pub(crate) fn all(&self, uuid: u128) -> Result<PlayerSettings> {
        if let Some(settings) = self
            .cache
            .lock()
            .expect("settings cache lock")
            .get_loaded(uuid)
        {
            return Ok(settings);
        }
        let loaded = self.storage.load_player(uuid)?;
        Ok(self
            .cache
            .lock()
            .expect("settings cache lock")
            .finish_load(uuid, loaded))
    }

    pub(crate) fn set(
        &self,
        uuid: u128,
        setting: SettingId,
        value: SettingValue,
    ) -> Result<SettingValue> {
        if !value.matches_kind(setting.value_kind()) {
            return Err(format!(
                "Value {:?} does not match setting {}",
                value,
                setting.id()
            ));
        }
        let current = self.all(uuid)?.get(setting);
        if current != value {
            self.storage.save_setting(uuid, setting, value)?;
            self.cache
                .lock()
                .expect("settings cache lock")
                .apply_update(uuid, setting, value);
        }
        Ok(value)
    }
}

fn get_manager() -> Result<Arc<SettingsManager>> {
    MANAGER
        .lock()
        .expect("settings manager lock")
        .as_ref()
        .map(Arc::clone)
        .ok_or_else(|| "Settings manager is not loaded".into())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let directory = std::env::temp_dir().join(format!(
            "rummo-settings-{label}-{}-{}",
            std::process::id(),
            timestamp.as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        directory
    }

    #[test]
    fn persisted_setting_ids_remain_backwards_compatible() {
        let persisted = [(SettingId::ShowBossBar, "showBossBar")];
        for (setting, expected_id) in persisted {
            match setting {
                SettingId::ShowBossBar => {}
            }
            assert_eq!(setting.id(), expected_id);
            assert_eq!(SettingId::from_id(expected_id), Some(setting));
            assert!(setting.default_value().matches_kind(setting.value_kind()));
        }
        assert_eq!(SettingId::ALL.len(), SettingId::COUNT);
        assert_eq!(SettingId::from_id("unknown"), None);
    }

    #[test]
    fn persists_player_settings_across_restarts_and_evicts_offline_cache() {
        let directory = temp_dir("persist-reload");
        let manager = SettingsManager::open(&directory).unwrap();

        let defaults = manager.player_joined(1).unwrap();
        assert!(defaults.show_boss_bar());
        assert_eq!(
            defaults.get(SettingId::ShowBossBar),
            SettingValue::Bool(true)
        );

        manager
            .set(1, SettingId::ShowBossBar, SettingValue::Bool(false))
            .unwrap();
        assert!(!manager.all(1).unwrap().show_boss_bar());

        manager.player_left(1);
        assert!(manager.cache.lock().unwrap().get_loaded(1).is_none());
        // Offline read still returns persisted value without leaking cache memory.
        assert!(!manager.all(1).unwrap().show_boss_bar());
        assert!(manager.cache.lock().unwrap().get_loaded(1).is_none());
        drop(manager);

        let reopened = SettingsManager::open(&directory).unwrap();
        let reloaded = reopened.player_joined(1).unwrap();
        assert!(!reloaded.show_boss_bar());

        // Another player keeps default values.
        assert!(reopened.player_joined(2).unwrap().show_boss_bar());

        // Toggling back to true persists as well.
        reopened
            .set(1, SettingId::ShowBossBar, SettingValue::Bool(true))
            .unwrap();
        drop(reopened);

        let reopened_again = SettingsManager::open(&directory).unwrap();
        assert!(reopened_again.player_joined(1).unwrap().show_boss_bar());
        drop(reopened_again);

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn parses_setting_values_strictly() {
        assert_eq!(
            SettingValueKind::Bool.parse("true"),
            Some(SettingValue::Bool(true))
        );
        assert_eq!(
            SettingValueKind::Bool.parse("false"),
            Some(SettingValue::Bool(false))
        );
        assert_eq!(SettingValueKind::Bool.parse("yes"), None);
        assert_eq!(SettingValueKind::Bool.parse("TRUE"), None);
        assert_eq!(
            SettingValueKind::Bool.clickable_options(),
            &[SettingValue::Bool(true), SettingValue::Bool(false)]
        );
    }
}
