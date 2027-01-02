use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use pumpkin_plugin_api::uuid::Uuid;
use pumpkin_plugin_api::{Context, Player, Result, Server};

use super::announcement::LevelAnnouncements;
use super::experience::ExperienceConfig;
use crate::storage::{Progress, SkillKey, SkillStorage};
use crate::ui::bossbar_manager::BossBarManager;

static MANAGER: Mutex<Option<Arc<SkillManager>>> = Mutex::new(None);
type LevelChangeHandler = Arc<dyn Fn(&Player, SkillType, u32) + Send + Sync>;

pub(crate) type SkillMask = u64;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
pub enum SkillType {
    Mining = 0,
    Axes = 1,
    Unarmed = 2,
    Swords = 3,
    Maces = 4,
    Spears = 5,
    Forging = 6,
    Acrobatics = 7,
    Woodcutting = 8,
    Herbalism = 9,
    Alchemy = 10,
    Excavation = 11,
    Taming = 12,
    Archery = 13,
    Crossbows = 14,
    Tridents = 15,
}

impl SkillType {
    pub(crate) const COUNT: usize = 16;
    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::Mining,
        Self::Axes,
        Self::Unarmed,
        Self::Swords,
        Self::Maces,
        Self::Spears,
        Self::Forging,
        Self::Acrobatics,
        Self::Woodcutting,
        Self::Herbalism,
        Self::Alchemy,
        Self::Excavation,
        Self::Taming,
        Self::Archery,
        Self::Crossbows,
        Self::Tridents,
    ];

    #[inline]
    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub(crate) const fn bit(self) -> SkillMask {
        1 << (self as u8)
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Mining => "mining",
            Self::Axes => "axes",
            Self::Unarmed => "unarmed",
            Self::Swords => "swords",
            Self::Maces => "maces",
            Self::Spears => "spears",
            Self::Forging => "forging",
            Self::Acrobatics => "acrobatics",
            Self::Woodcutting => "woodcutting",
            Self::Herbalism => "herbalism",
            Self::Alchemy => "alchemy",
            Self::Excavation => "excavation",
            Self::Taming => "taming",
            Self::Archery => "archery",
            Self::Crossbows => "crossbows",
            Self::Tridents => "tridents",
        }
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        match id {
            "mining" => Some(Self::Mining),
            "axes" => Some(Self::Axes),
            "unarmed" => Some(Self::Unarmed),
            "swords" => Some(Self::Swords),
            "maces" => Some(Self::Maces),
            "spears" => Some(Self::Spears),
            "forging" => Some(Self::Forging),
            "acrobatics" => Some(Self::Acrobatics),
            "woodcutting" => Some(Self::Woodcutting),
            "herbalism" => Some(Self::Herbalism),
            "alchemy" => Some(Self::Alchemy),
            "excavation" => Some(Self::Excavation),
            "taming" => Some(Self::Taming),
            "archery" => Some(Self::Archery),
            "crossbows" => Some(Self::Crossbows),
            "tridents" => Some(Self::Tridents),
            _ => None,
        }
    }

    pub(crate) const fn name_key(self) -> &'static str {
        match self {
            Self::Mining => "skill.mining",
            Self::Axes => "skill.axes",
            Self::Unarmed => "skill.unarmed",
            Self::Swords => "skill.swords",
            Self::Maces => "skill.maces",
            Self::Spears => "skill.spears",
            Self::Forging => "skill.forging",
            Self::Acrobatics => "skill.acrobatics",
            Self::Woodcutting => "skill.woodcutting",
            Self::Herbalism => "skill.herbalism",
            Self::Alchemy => "skill.alchemy",
            Self::Excavation => "skill.excavation",
            Self::Taming => "skill.taming",
            Self::Archery => "skill.archery",
            Self::Crossbows => "skill.crossbows",
            Self::Tridents => "skill.tridents",
        }
    }
}

const _: () = {
    assert!(SkillType::ALL.len() <= SkillMask::BITS as usize);
    let mut i = 0;
    while i < SkillType::ALL.len() {
        assert!(SkillType::ALL[i].index() == i);
        let expected: SkillMask = 1 << i;
        assert!(SkillType::ALL[i].bit() == expected);
        i += 1;
    }
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ChildSkillType {
    Salvage,
    Smelting,
}

impl ChildSkillType {
    #[cfg(test)]
    pub(crate) const COUNT: usize = 2;
    #[cfg(test)]
    pub(crate) const ALL: [Self; Self::COUNT] = [Self::Salvage, Self::Smelting];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Salvage => "salvage",
            Self::Smelting => "smelting",
        }
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        match id {
            "salvage" => Some(Self::Salvage),
            "smelting" => Some(Self::Smelting),
            _ => None,
        }
    }

    pub(crate) const fn name_key(self) -> &'static str {
        match self {
            Self::Salvage => "skill.salvage",
            Self::Smelting => "skill.smelting",
        }
    }

    /// Parent skills whose average level determines this child skill's derived level.
    ///
    /// Salvage derives from `Forging` alone until `Fishing` is added as a primary skill,
    /// at which point adding `SkillType::Fishing` here automatically switches it to
    /// `floor((forging + fishing) / 2)`.
    pub(crate) const fn parents(self) -> &'static [SkillType] {
        match self {
            Self::Salvage => &[SkillType::Forging],
            Self::Smelting => &[SkillType::Mining, SkillType::Forging],
        }
    }
}

/// Computes a derived child skill level as `floor(sum(parent_levels) / parent_levels.len())`.
pub(crate) fn derived_child_level(parent_levels: &[u32]) -> u32 {
    if parent_levels.is_empty() {
        return 0;
    }
    let total: u64 = parent_levels.iter().map(|&level| u64::from(level)).sum();
    (total / parent_levels.len() as u64) as u32
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChildSkillInfo {
    pub player_uuid: u128,
    pub skill_id: &'static str,
    pub level: u32,
    pub parents: Vec<(SkillType, u32)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SkillInfo {
    pub player_uuid: u128,
    pub skill_id: &'static str,
    pub level: u32,
    /// Progress within the current level.
    pub experience: u32,
    /// Total experience required to advance from the current level.
    pub required_experience: Option<u32>,
}

pub struct SkillManager {
    boss_bars: Arc<BossBarManager>,
    config: ExperienceConfig,
    announcements: LevelAnnouncements,
    storage: Arc<SkillStorage>,
    server: Option<Arc<Server>>,
    level_change_handler: OnceLock<LevelChangeHandler>,
}

impl SkillManager {
    /// Adds experience, carrying any surplus across levels.
    pub fn add_exp(player: &Player, skill_type: SkillType, exp: u32) -> Result<SkillInfo> {
        Self::add_exp_with_uuid(player, player_uuid(player), skill_type, exp)
    }

    pub(crate) fn add_exp_with_uuid(
        player: &Player,
        uuid: u128,
        skill_type: SkillType,
        exp: u32,
    ) -> Result<SkillInfo> {
        Self::update_skill_with_uuid(player, uuid, skill_type, |config, current| {
            config.advance(
                current.level,
                u64::from(current.experience) + u64::from(exp),
            )
        })
    }

    /// Replaces the current level's progress. Surplus experience advances levels.
    pub fn set_exp(player: &Player, skill_type: SkillType, exp: u32) -> Result<SkillInfo> {
        Self::update_skill(player, skill_type, |config, current| {
            config.advance(current.level, u64::from(exp))
        })
    }

    /// Sets the level and keeps as much current progress as the target level allows.
    pub(crate) fn set_level(
        player: &Player,
        skill_type: SkillType,
        level: u32,
    ) -> Result<SkillInfo> {
        let max_level = Self::max_level()?;
        if level == 0 || level > max_level {
            return Err(format!("Skill level must be between 1 and {max_level}"));
        }
        Self::update_skill(player, skill_type, |config, current| {
            config.progress_at_level(level, current.experience)
        })
    }

    /// Adds levels up to the maximum while preserving current progress.
    pub(crate) fn add_level(
        player: &Player,
        skill_type: SkillType,
        levels: u32,
    ) -> Result<SkillInfo> {
        Self::update_skill(player, skill_type, |config, current| {
            config.progress_at_level(
                current.level.saturating_add(levels).min(config.max_level()),
                current.experience,
            )
        })
    }

    pub(crate) fn max_level() -> Result<u32> {
        Ok(get_manager()?.config.max_level())
    }

    pub fn get_skill(player: &Player, skill_type: SkillType) -> Result<SkillInfo> {
        let key = skill_key(player, skill_type);
        let manager = get_manager()?;
        let progress = manager.storage.progress(key)?;
        Ok(skill_info(&manager.config, key, progress))
    }

    pub(crate) fn get_level(player: &Player, skill_type: SkillType) -> Result<u32> {
        Self::get_level_by_uuid(player_uuid(player), skill_type)
    }

    pub(crate) fn get_level_by_uuid(uuid: u128, skill_type: SkillType) -> Result<u32> {
        let manager = get_manager()?;
        Ok(manager.storage.progress((uuid, skill_type))?.level)
    }

    pub(crate) fn get_child_level_by_uuid(uuid: u128, child: ChildSkillType) -> Result<u32> {
        let manager = get_manager()?;
        let mut parent_levels = Vec::with_capacity(child.parents().len());
        for &parent in child.parents() {
            parent_levels.push(manager.storage.progress((uuid, parent))?.level);
        }
        Ok(derived_child_level(&parent_levels))
    }

    pub(crate) fn get_child_skill(
        player: &Player,
        child: ChildSkillType,
    ) -> Result<ChildSkillInfo> {
        let uuid = player_uuid(player);
        let manager = get_manager()?;
        let mut parents = Vec::with_capacity(child.parents().len());
        let mut parent_levels = Vec::with_capacity(child.parents().len());
        for &parent in child.parents() {
            let level = manager.storage.progress((uuid, parent))?.level;
            parents.push((parent, level));
            parent_levels.push(level);
        }
        Ok(ChildSkillInfo {
            player_uuid: uuid,
            skill_id: child.id(),
            level: derived_child_level(&parent_levels),
            parents,
        })
    }

    pub(crate) fn on_player_join_uuid(uuid: u128) -> Result<()> {
        let manager = get_manager()?;
        manager.storage.player_joined(uuid)
    }

    pub(crate) fn on_player_leave_uuid(uuid: u128) {
        let Ok(manager) = get_manager() else {
            return;
        };
        manager.storage.player_left(uuid);
    }

    pub(crate) fn initialize(context: &Context, boss_bars: Arc<BossBarManager>) -> Result<()> {
        let data_folder = context.get_data_folder();
        let directory = Path::new(&data_folder);
        let server = Arc::new(context.get_server());
        let manager = Arc::new(Self::open(directory, boss_bars, Some(Arc::clone(&server)))?);
        let storage = Arc::clone(&manager.storage);
        for player in server.get_all_players() {
            storage.player_joined(player_uuid(&player))?;
        }
        *MANAGER.lock().expect("skill manager lock") = Some(manager);
        storage.schedule_autosave();
        Ok(())
    }

    pub(crate) fn set_level_change_handler(handler: LevelChangeHandler) -> Result<()> {
        let manager = get_manager()?;
        let _ = manager.level_change_handler.set(handler);
        Ok(())
    }

    pub(crate) async fn shutdown() -> Result<()> {
        let manager = MANAGER.lock().expect("skill manager lock").take();
        if let Some(manager) = manager {
            // Flush and close storage before awaiting UI cleanup so an interrupted unload cannot drop data or leave the database open.
            let flush_result = manager.storage.shutdown();
            let boss_bars = Arc::clone(&manager.boss_bars);
            drop(manager);
            boss_bars.shutdown().await;
            flush_result?;
        }
        Ok(())
    }

    fn open(
        directory: &Path,
        boss_bars: Arc<BossBarManager>,
        server: Option<Arc<Server>>,
    ) -> Result<Self> {
        let config = ExperienceConfig::load(&directory.join("experience.toml"))?;
        let announcements = LevelAnnouncements::load(&directory.join("announcements.toml"))?;
        let storage = Arc::new(SkillStorage::open(directory)?);
        Ok(Self {
            boss_bars,
            config,
            announcements,
            storage,
            server,
            level_change_handler: OnceLock::new(),
        })
    }

    fn update_skill(
        player: &Player,
        skill_type: SkillType,
        update: impl FnOnce(&ExperienceConfig, Progress) -> Progress,
    ) -> Result<SkillInfo> {
        Self::update_skill_with_uuid(player, player_uuid(player), skill_type, update)
    }

    fn update_skill_with_uuid(
        player: &Player,
        uuid: u128,
        skill_type: SkillType,
        update: impl FnOnce(&ExperienceConfig, Progress) -> Progress,
    ) -> Result<SkillInfo> {
        let key = (uuid, skill_type);
        let manager = get_manager()?;
        let (info, previous_level) = apply_progress_update(
            &manager.storage,
            &manager.config,
            &manager.boss_bars,
            key,
            |current| update(&manager.config, current),
        )?;
        if info.level != previous_level {
            if let Some(handler) = manager.level_change_handler.get() {
                handler(player, skill_type, info.level);
            }
            if let Some(server) = manager.server.as_deref() {
                manager.announcements.announce_if_milestone(
                    server,
                    player,
                    skill_type,
                    previous_level,
                    info.level,
                );
            }
        }
        Ok(info)
    }

    #[cfg(test)]
    fn update_experience(
        &self,
        key: SkillKey,
        experience: impl FnOnce(u32) -> u64,
    ) -> Result<(SkillInfo, u32)> {
        apply_progress_update(
            &self.storage,
            &self.config,
            &self.boss_bars,
            key,
            |current| {
                self.config
                    .advance(current.level, experience(current.experience))
            },
        )
    }

    #[cfg(test)]
    fn update_level(
        &self,
        key: SkillKey,
        level: impl FnOnce(u32) -> u32,
    ) -> Result<(SkillInfo, u32)> {
        apply_progress_update(
            &self.storage,
            &self.config,
            &self.boss_bars,
            key,
            |current| {
                self.config
                    .progress_at_level(level(current.level), current.experience)
            },
        )
    }
}

fn apply_progress_update(
    storage: &SkillStorage,
    config: &ExperienceConfig,
    boss_bars: &BossBarManager,
    key: SkillKey,
    update: impl FnOnce(Progress) -> Progress,
) -> Result<(SkillInfo, u32)> {
    let (previous, progress) = storage.update(key, update)?;
    let info = skill_info(config, key, progress);
    if progress != previous {
        boss_bars.experience_updated(key.1, info);
    }
    Ok((info, previous.level))
}

fn skill_info(
    config: &ExperienceConfig,
    (player_uuid, skill_type): SkillKey,
    progress: Progress,
) -> SkillInfo {
    SkillInfo {
        player_uuid,
        skill_id: skill_type.id(),
        level: progress.level,
        experience: progress.experience,
        required_experience: (progress.level < config.max_level())
            .then(|| config.required_experience(progress.level)),
    }
}

fn skill_key(player: &Player, skill_type: SkillType) -> SkillKey {
    (player_uuid(player), skill_type)
}

pub(crate) fn player_uuid(player: &Player) -> u128 {
    from_pumpkin_uuid(player.get_id())
}

pub(crate) const fn from_pumpkin_uuid(uuid: Uuid) -> u128 {
    ((uuid.high as u128) << 64) | (uuid.low as u128)
}

pub(crate) fn to_pumpkin_uuid(uuid: u128) -> Uuid {
    Uuid {
        high: (uuid >> 64) as u64,
        low: uuid as u64,
    }
}

fn get_manager() -> Result<Arc<SkillManager>> {
    MANAGER
        .lock()
        .expect("skill manager lock")
        .as_ref()
        .map(Arc::clone)
        .ok_or_else(|| "Skill manager is not loaded".into())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn persists_level_and_experience_on_flush_and_shutdown() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let directory = std::env::temp_dir().join(format!(
            "rummo-skills-{}-{}",
            std::process::id(),
            timestamp.as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let boss_bars = Arc::new(BossBarManager::load(&directory.join("bossbar.toml")).unwrap());
        let manager = SkillManager::open(&directory, boss_bars, None).unwrap();
        let key = (1, SkillType::Mining);

        let (skill, previous_level) = manager.update_experience(key, |_| 4005).unwrap();
        assert_eq!((skill.level, skill.experience), (3, 5));
        assert_eq!(skill.required_experience, Some(2001));
        assert_eq!(previous_level, 1);
        assert_eq!(
            manager
                .announcements
                .milestone_reached(previous_level, skill.level),
            None
        );
        let saved = manager.storage.persisted_progress(key).unwrap();
        assert_eq!(saved, Progress::default());

        manager.storage.flush_pending().unwrap();
        let saved = manager.storage.persisted_progress(key).unwrap();
        assert_eq!(
            saved,
            Progress {
                level: 3,
                experience: 5
            }
        );

        let axes_key = (1, SkillType::Axes);
        assert_eq!(
            SkillType::from_id(SkillType::Maces.id()),
            Some(SkillType::Maces)
        );
        assert_eq!(SkillType::Maces.id(), "maces");
        assert_eq!(SkillType::Maces.name_key(), "skill.maces");
        assert_eq!(
            SkillType::from_id(SkillType::Spears.id()),
            Some(SkillType::Spears)
        );
        assert_eq!(SkillType::Spears.id(), "spears");
        assert_eq!(SkillType::Spears.name_key(), "skill.spears");
        assert_eq!(
            SkillType::from_id(SkillType::Herbalism.id()),
            Some(SkillType::Herbalism)
        );
        assert_eq!(SkillType::Herbalism.id(), "herbalism");
        assert_eq!(SkillType::Herbalism.name_key(), "skill.herbalism");
        assert_eq!(
            SkillType::from_id(SkillType::Alchemy.id()),
            Some(SkillType::Alchemy)
        );
        assert_eq!(SkillType::Alchemy.id(), "alchemy");
        assert_eq!(SkillType::Alchemy.name_key(), "skill.alchemy");
        assert_eq!(
            SkillType::from_id(SkillType::Excavation.id()),
            Some(SkillType::Excavation)
        );
        assert_eq!(SkillType::Excavation.id(), "excavation");
        assert_eq!(SkillType::Excavation.name_key(), "skill.excavation");
        assert_eq!(
            SkillType::from_id(SkillType::Taming.id()),
            Some(SkillType::Taming)
        );
        assert_eq!(SkillType::Taming.id(), "taming");
        assert_eq!(SkillType::Taming.name_key(), "skill.taming");
        assert_eq!(
            SkillType::from_id(SkillType::Archery.id()),
            Some(SkillType::Archery)
        );
        assert_eq!(SkillType::Archery.id(), "archery");
        assert_eq!(SkillType::Archery.name_key(), "skill.archery");
        assert_eq!(
            SkillType::from_id(SkillType::Crossbows.id()),
            Some(SkillType::Crossbows)
        );
        assert_eq!(SkillType::Crossbows.id(), "crossbows");
        assert_eq!(SkillType::Crossbows.name_key(), "skill.crossbows");
        assert_eq!(
            SkillType::from_id(SkillType::Tridents.id()),
            Some(SkillType::Tridents)
        );
        assert_eq!(SkillType::Tridents.id(), "tridents");
        assert_eq!(SkillType::Tridents.name_key(), "skill.tridents");
        assert_eq!(SkillType::Tridents.bit(), 1 << 15);
        let (axes_skill, previous_level) = manager.update_experience(axes_key, |_| 4).unwrap();
        assert_eq!(axes_skill.level, previous_level);
        manager.update_experience(axes_key, |_| 2005).unwrap();
        manager.update_experience(key, |_| 2001 + 2000).unwrap();
        let (skill, previous_level) = manager.update_level(key, |_| 1).unwrap();
        assert_eq!((skill.level, skill.experience), (1, 1999));
        assert_ne!(skill.level, previous_level);

        let (maxed, previous_level) = manager.update_level(key, |_| 150).unwrap();
        assert_eq!((maxed.level, maxed.experience), (100, 1999));
        assert_eq!(maxed.required_experience, None);
        assert_eq!(previous_level, 1);
        assert_eq!(
            manager
                .announcements
                .milestone_reached(previous_level, maxed.level),
            Some(100)
        );
        let (skill, previous_level) = manager.update_level(key, |_| 1).unwrap();
        assert_eq!((skill.level, skill.experience), (1, 1999));
        assert_eq!(previous_level, 100);
        assert_eq!(
            manager
                .announcements
                .milestone_reached(previous_level, skill.level),
            None
        );

        *MANAGER.lock().unwrap() = Some(Arc::new(manager));
        let shutdown_result = {
            let mut future = std::pin::pin!(SkillManager::shutdown());
            let mut context = std::task::Context::from_waker(std::task::Waker::noop());
            match future.as_mut().poll(&mut context) {
                std::task::Poll::Ready(result) => Some(result),
                std::task::Poll::Pending => None,
            }
            .unwrap()
        };
        shutdown_result.unwrap();
        let storage = SkillStorage::open(&directory).unwrap();
        assert_eq!(
            storage.progress(key).unwrap(),
            Progress {
                level: 1,
                experience: 1999
            }
        );
        assert_eq!(
            storage.progress(axes_key).unwrap(),
            Progress {
                level: 2,
                experience: 5
            }
        );
        drop(storage);

        fs::remove_file(directory.join("skills.redb")).unwrap();
        fs::remove_file(directory.join("experience.toml")).unwrap();
        fs::remove_file(directory.join("announcements.toml")).unwrap();
        fs::remove_file(directory.join("bossbar.toml")).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn derives_child_skill_level_as_floored_parent_average() {
        assert_eq!(derived_child_level(&[]), 0);
        assert_eq!(derived_child_level(&[1]), 1);
        assert_eq!(derived_child_level(&[47]), 47);
        assert_eq!(derived_child_level(&[1, 1]), 1);
        assert_eq!(derived_child_level(&[1, 2]), 1);
        assert_eq!(derived_child_level(&[35, 36]), 35);
        assert_eq!(derived_child_level(&[100, 100]), 100);
        assert_eq!(derived_child_level(&[u32::MAX, u32::MAX]), u32::MAX);

        assert_eq!(ChildSkillType::Salvage.id(), "salvage");
        assert_eq!(
            ChildSkillType::from_id("salvage"),
            Some(ChildSkillType::Salvage)
        );
        assert_eq!(ChildSkillType::Smelting.id(), "smelting");
        assert_eq!(
            ChildSkillType::from_id("smelting"),
            Some(ChildSkillType::Smelting)
        );
        assert_eq!(ChildSkillType::from_id("unknown"), None);
        assert_eq!(ChildSkillType::Salvage.name_key(), "skill.salvage");
        assert_eq!(ChildSkillType::Salvage.parents(), &[SkillType::Forging]);
        assert_eq!(ChildSkillType::Smelting.name_key(), "skill.smelting");
        assert_eq!(
            ChildSkillType::Smelting.parents(),
            &[SkillType::Mining, SkillType::Forging]
        );
    }

    #[test]
    fn skill_type_bits_are_unique_and_match_all_indices() {
        assert!(SkillType::COUNT <= SkillMask::BITS as usize);
        let mut seen: SkillMask = 0;
        for (idx, &skill) in SkillType::ALL.iter().enumerate() {
            assert_eq!(skill.index(), idx);
            let bit = skill.bit();
            assert_eq!(bit, 1 << idx);
            assert_eq!(seen & bit, 0, "duplicate bit for {skill:?}");
            seen |= bit;
            assert_eq!(SkillType::from_id(skill.id()), Some(skill));
        }
        assert_eq!(seen.count_ones() as usize, SkillType::COUNT);
    }
}
