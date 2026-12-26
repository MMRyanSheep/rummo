use pumpkin_plugin_api::block_entity::ContainerBlockEntity;
use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::{ItemStack, ItemStackExt, World};

use super::OUTPUT_SLOT;
use super::config::SecondSmeltConfig;

/// Returns the Second Smelt trigger probability in `[0.0, 1.0]` for `level`.
pub(crate) fn chance(config: &SecondSmeltConfig, level: u32) -> f64 {
    if level < config.unlock_level || config.max_level == 0 {
        return 0.0;
    }
    let ratio = f64::from(level.min(config.max_level)) / f64::from(config.max_level);
    (ratio * config.max_chance).clamp(0.0, 1.0)
}

pub(crate) fn should_trigger(config: &SecondSmeltConfig, level: u32, draw: f64) -> bool {
    let p = chance(config, level);
    p > 0.0 && draw < p
}

pub(crate) fn roll(config: &SecondSmeltConfig, level: u32) -> bool {
    should_trigger(config, level, fastrand::f64())
}

/// Delivers 1 bonus smelted item right before Pumpkin's `craft_recipe()` runs.
///
/// `FurnaceSmeltEvent` fires after `can_accept_output` succeeds and before `craft_recipe()` adds
/// the normal output item, so slot 2 is either empty (`None`) or already holds `result_item`.
/// Adding 1 here lets `craft_recipe()` apply the normal +1 in the same tick; if adding 1 would
/// reach `max_count` and prevent `craft_recipe()` from accepting output (e.g. `63` -> `64` or an
/// unstackable item), we drop the bonus item at the furnace instead.
pub(crate) async fn grant_bonus_output(
    world: &World,
    container: &ContainerBlockEntity,
    pos: BlockPos,
    result_item: &str,
) {
    let (count, max_count) = match container.get_stack(OUTPUT_SLOT) {
        Some(existing) => (existing.get_count().await, existing.get_max_count().await),
        None => (0, ItemStack::of(result_item, 1).get_max_count().await),
    };
    if count.saturating_add(1) < max_count {
        container
            .set_stack(OUTPUT_SLOT, Some(ItemStack::of(result_item, count + 1)))
            .await;
    } else {
        world.drop_stack(pos, ItemStack::of(result_item, 1)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::smelting::config::SmeltingConfig;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn default_second_smelt() -> SecondSmeltConfig {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-second-smelt-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));
        let config = SmeltingConfig::load(&path).unwrap();
        fs::remove_file(&path).unwrap();
        config.second_smelt
    }

    #[test]
    fn scales_chance_linearly_and_caps_at_max_level() {
        let config = default_second_smelt();
        assert_eq!(chance(&config, 0), 0.0);
        assert!((chance(&config, 1) - 0.01).abs() < 1e-12);
        assert!((chance(&config, 50) - 0.50).abs() < 1e-12);
        assert!((chance(&config, 100) - 1.0).abs() < 1e-12);
        assert!((chance(&config, 250) - 1.0).abs() < 1e-12);

        assert!(!should_trigger(&config, 0, 0.0));
        assert!(should_trigger(&config, 50, 0.49));
        assert!(!should_trigger(&config, 50, 0.50));
        assert!(should_trigger(&config, 100, 0.999_999));
    }

    #[test]
    fn respects_unlock_level_and_partial_cap() {
        let mut config = default_second_smelt();
        config.unlock_level = 20;
        config.max_chance = 0.5;
        assert_eq!(chance(&config, 19), 0.0);
        assert!((chance(&config, 20) - 0.10).abs() < 1e-12);
        assert!((chance(&config, 100) - 0.50).abs() < 1e-12);
    }
}
