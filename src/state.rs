//! Immutable container holding loaded plugin configurations and shared runtime services.

use std::path::Path;
use std::sync::Arc;

use pumpkin_plugin_api::Result;

use crate::abilities::ability_registry::AbilityRegistry;
use crate::mana::config::ManaConfig;
use crate::skills::alchemy::config::AlchemyConfig;
use crate::skills::block_experience::BlockExperienceConfig;
use crate::skills::combat::CombatConfig;
use crate::skills::excavation::{config::ExcavationConfig, treasures::ExcavationTreasureIndex};
use crate::skills::forging::{ChestWindowTemplate, ForgingSessions};
use crate::skills::herbalism::config::HerbalismConfig;
use crate::skills::mining::MiningEffects;
use crate::skills::salvage::{SalvageConfig, SalvageSessions, SalvageWindowTemplate};
use crate::skills::smelting::config::SmeltingConfig;
use crate::ui::bossbar_manager::BossBarManager;
use crate::ui::skill_panel::SkillPanelContext;

/// Shared, immutable runtime state loaded during `Plugin::on_load` and distributed via `Arc`.
pub(crate) struct PluginState {
    pub(crate) block_experience: BlockExperienceConfig,
    pub(crate) mana: ManaConfig,
    pub(crate) mining_effects: MiningEffects,
    pub(crate) boss_bars: Arc<BossBarManager>,
    pub(crate) ability_registry: AbilityRegistry,
    pub(crate) herbalism: HerbalismConfig,
    pub(crate) excavation: Arc<ExcavationConfig>,
    pub(crate) excavation_treasures: ExcavationTreasureIndex,
    pub(crate) combat: CombatConfig,
    pub(crate) alchemy: AlchemyConfig,
    pub(crate) salvage: Arc<SalvageConfig>,
    pub(crate) smelting: SmeltingConfig,
    pub(crate) forging_window: ChestWindowTemplate,
    pub(crate) forging_sessions: Arc<ForgingSessions>,
    pub(crate) salvage_window: SalvageWindowTemplate,
    pub(crate) salvage_sessions: Arc<SalvageSessions>,
}

impl PluginState {
    /// Loads all configs and builds shared runtime services from the plugin data directory.
    ///
    /// Requires `i18n::load` to have completed first so UI templates can prebuild server-default
    /// localized text.
    pub(crate) async fn load(directory: &Path) -> Result<Self> {
        let block_experience = BlockExperienceConfig::load(directory)?;
        let mana = ManaConfig::load(&directory.join("mana.toml"))?;
        let mining_effects = MiningEffects::load(&directory.join("mining.toml"))?;
        let boss_bars = Arc::new(BossBarManager::load(&directory.join("bossbar.toml"))?);
        let ability_registry = AbilityRegistry::load(&directory.join("abilities.toml"))?;
        let herbalism = HerbalismConfig::load(&directory.join("herbalism.toml"))?;
        let excavation = Arc::new(ExcavationConfig::load(
            &directory.join("excavation_treasures.toml"),
        )?);
        let excavation_treasures =
            ExcavationTreasureIndex::build(Arc::clone(&excavation), &block_experience);
        let combat = CombatConfig::load(directory)?;
        let alchemy = AlchemyConfig::load(&directory.join("alchemy.toml"))?;
        let salvage = Arc::new(SalvageConfig::load(&directory.join("salvage.toml"))?);
        let smelting = SmeltingConfig::load(&directory.join("smelting.toml"))?;
        let forging_window = ChestWindowTemplate::forging().await;
        let forging_sessions = Arc::new(ForgingSessions::default());
        let salvage_window = SalvageWindowTemplate::salvage().await;
        let salvage_sessions = Arc::new(SalvageSessions::new(Arc::clone(&salvage)));

        Ok(Self {
            block_experience,
            mana,
            mining_effects,
            boss_bars,
            ability_registry,
            herbalism,
            excavation,
            excavation_treasures,
            combat,
            alchemy,
            salvage,
            smelting,
            forging_window,
            forging_sessions,
            salvage_window,
            salvage_sessions,
        })
    }

    /// Borrows the subset of loaded configs needed to render `/<skill>` panels.
    pub(crate) fn panel_context(&self) -> SkillPanelContext<'_> {
        SkillPanelContext {
            mining_effects: &self.mining_effects,
            herbalism_config: &self.herbalism,
            excavation_config: &self.excavation,
            swords_config: &self.combat.swords,
            maces_config: &self.combat.maces,
            spears_config: &self.combat.spears,
            alchemy_config: &self.alchemy,
            salvage_config: &self.salvage,
            smelting_config: &self.smelting,
            ability_registry: &self.ability_registry,
        }
    }
}
