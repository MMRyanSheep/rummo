//! Skill persistence for existing redb databases.

use std::path::{Path, PathBuf};

use pumpkin_plugin_api::Result;
use redb::{Database, Durability, ReadableDatabase, TableDefinition};

use crate::skills::skill_manager::SkillType;

use super::{PlayerSkills, Progress, SkillRows};

// (player_uuid, skill_id) -> (level, experience)
const SKILLS: TableDefinition<(u128, &str), (u32, u32)> = TableDefinition::new("skills");

pub(super) struct SkillDatabase {
    path: PathBuf,
    database: Database,
}

impl SkillDatabase {
    pub(super) fn open(directory: &Path) -> Result<Self> {
        let path = directory.join("skills.redb");
        let database = Self::initialize(&path)
            .map_err(|error| format!("Cannot initialize {}: {error}", path.display()))?;
        Ok(Self { path, database })
    }

    fn initialize(path: &Path) -> Result<Database, redb::Error> {
        let database = Database::create(path)?;
        let transaction = database.begin_write()?;
        transaction.open_table(SKILLS)?;
        transaction.commit()?;
        Ok(database)
    }

    pub(super) fn load_player(&self, uuid: u128) -> Result<PlayerSkills> {
        self.read_player(uuid)
            .map_err(|error| format!("Cannot load {}: {error}", self.path.display()))
    }

    fn read_player(&self, uuid: u128) -> Result<PlayerSkills, redb::Error> {
        let transaction = self.database.begin_read()?;
        let table = transaction.open_table(SKILLS)?;
        let mut skills = PlayerSkills::new();
        for row in table.range((uuid, "")..)? {
            let (key, value) = row?;
            let (row_uuid, id) = key.value();
            if row_uuid != uuid {
                break;
            }
            if let Some(skill_type) = SkillType::from_id(id) {
                let (level, experience) = value.value();
                skills.insert(skill_type, Progress { level, experience });
            }
        }
        Ok(skills)
    }

    /// Commits rows without `fsync` to avoid stalling server ticks during periodic autosave.
    pub(super) fn commit(&self, rows: &SkillRows) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        self.write_rows(rows, Durability::None)
            .map_err(|error| format!("Cannot save {}: {error}", self.path.display()))
    }

    /// Durably commits remaining rows and flushes earlier non-durable commits to disk on shutdown.
    pub(super) fn commit_durable(&self, rows: &SkillRows) -> Result<()> {
        self.write_rows(rows, Durability::Immediate)
            .map_err(|error| format!("Cannot save {}: {error}", self.path.display()))
    }

    fn write_rows(&self, rows: &SkillRows, durability: Durability) -> Result<(), redb::Error> {
        let mut transaction = self.database.begin_write()?;
        transaction.set_durability(durability)?;
        if !rows.is_empty() {
            let mut table = transaction.open_table(SKILLS)?;
            for (&uuid, skills) in rows {
                for (&skill_type, progress) in skills {
                    table.insert(
                        (uuid, skill_type.id()),
                        (progress.level, progress.experience),
                    )?;
                }
            }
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
    fn redb_skills_table_name_remains_backwards_compatible() {
        assert_eq!(SKILLS.name(), "skills");
    }
}
