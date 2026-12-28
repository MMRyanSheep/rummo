//! Persistent storage for per-player settings in `player_settings.redb`.

use std::path::{Path, PathBuf};

use pumpkin_plugin_api::Result;
use redb::{Database, Durability, ReadableDatabase, TableDefinition};

use super::{PlayerSettings, SettingId, SettingValue};

// (player_uuid, setting_id) -> serialized setting value
const PLAYER_SETTINGS: TableDefinition<(u128, &str), &str> =
    TableDefinition::new("player_settings");

pub(super) struct SettingsStorage {
    path: PathBuf,
    database: Database,
}

impl SettingsStorage {
    pub(super) fn open(directory: &Path) -> Result<Self> {
        let path = directory.join("player_settings.redb");
        let database = Self::initialize(&path)
            .map_err(|error| format!("Cannot initialize {}: {error}", path.display()))?;
        Ok(Self { path, database })
    }

    fn initialize(path: &Path) -> Result<Database, redb::Error> {
        let database = Database::create(path)?;
        let transaction = database.begin_write()?;
        transaction.open_table(PLAYER_SETTINGS)?;
        transaction.commit()?;
        Ok(database)
    }

    pub(super) fn load_player(&self, uuid: u128) -> Result<PlayerSettings> {
        self.read_player(uuid)
            .map_err(|error| format!("Cannot load {}: {error}", self.path.display()))
    }

    fn read_player(&self, uuid: u128) -> Result<PlayerSettings, redb::Error> {
        let transaction = self.database.begin_read()?;
        let table = transaction.open_table(PLAYER_SETTINGS)?;
        let mut settings = PlayerSettings::default();
        for row in table.range((uuid, "")..)? {
            let (key, value) = row?;
            let (row_uuid, id) = key.value();
            if row_uuid != uuid {
                break;
            }
            if let Some(setting) = SettingId::from_id(id)
                && let Some(parsed) = setting.value_kind().parse(value.value())
            {
                let _ = settings.set(setting, parsed);
            }
        }
        Ok(settings)
    }

    pub(super) fn save_setting(
        &self,
        uuid: u128,
        setting: SettingId,
        value: SettingValue,
    ) -> Result<()> {
        self.write_setting(uuid, setting, value)
            .map_err(|error| format!("Cannot save {}: {error}", self.path.display()))
    }

    fn write_setting(
        &self,
        uuid: u128,
        setting: SettingId,
        value: SettingValue,
    ) -> Result<(), redb::Error> {
        let mut transaction = self.database.begin_write()?;
        transaction.set_durability(Durability::Immediate)?;
        {
            let mut table = transaction.open_table(PLAYER_SETTINGS)?;
            table.insert((uuid, setting.id()), value.as_str())?;
        }
        transaction.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use redb::TableHandle;

    #[test]
    fn redb_settings_table_name_remains_backwards_compatible() {
        assert_eq!(PLAYER_SETTINGS.name(), "player_settings");
    }
}
