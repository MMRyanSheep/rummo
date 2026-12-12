//! Skill persistence for existing redb databases.

use std::path::{Path, PathBuf};

use pumpkin_plugin_api::Result;
use redb::{Database, ReadableDatabase, TableDefinition};

use crate::skills::skill_manager::SkillType;

use super::{PlayerSkills, Progress, SkillRows};

// (player_uuid, skill_id) -> (level, experience)
const SKILLS: TableDefinition<(u128, &str), (u32, u32)> = TableDefinition::new("skills");

pub(super) struct SkillDatabase {
    path: PathBuf,
}

impl SkillDatabase {
    pub(super) fn open(directory: &Path) -> Result<Self> {
        let path = directory.join("skills.redb");
        Self::initialize(&path)
            .map_err(|error| format!("Cannot initialize {}: {error}", path.display()))?;
        Ok(Self { path })
    }

    fn initialize(path: &Path) -> Result<(), redb::Error> {
        let database = Database::create(path)?;
        let transaction = database.begin_write()?;
        transaction.open_table(SKILLS)?;
        transaction.commit()?;
        Ok(())
    }

    pub(super) fn load_player(&self, uuid: u128) -> Result<PlayerSkills> {
        self.read_player(uuid)
            .map_err(|error| format!("Cannot load {}: {error}", self.path.display()))
    }

    fn read_player(&self, uuid: u128) -> Result<PlayerSkills, redb::Error> {
        let database = Database::open(&self.path)?;
        let transaction = database.begin_read()?;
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

    pub(super) fn commit(&self, rows: &SkillRows) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        self.write_rows(rows)
            .map_err(|error| format!("Cannot save {}: {error}", self.path.display()))
    }

    fn write_rows(&self, rows: &SkillRows) -> Result<(), redb::Error> {
        let database = Database::open(&self.path)?;
        let transaction = database.begin_write()?;
        {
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
