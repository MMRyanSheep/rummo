use std::sync::OnceLock;

use pumpkin_plugin_api::{Block, BlockTypeExt, Player, Result};

use super::config::DoubleDropsConfig;
use crate::abilities::ability_manager::AbilityId;
use crate::abilities::active_ability_manager;
use crate::keys::RegistryKey;
use crate::skills::block_experience::BlockExperienceConfig;
use crate::skills::mining::drop_multiplier_service::DropMultiplier;
use crate::skills::skill_manager::{SkillManager, SkillType, player_uuid};

static HERBALISM_DROP_STATES: OnceLock<HerbalismDropTable> = OnceLock::new();

struct HerbalismDropTable {
    words: Box<[u64]>,
}

impl HerbalismDropTable {
    fn from_state_ids(state_count: usize, state_ids: impl IntoIterator<Item = u16>) -> Self {
        let mut words = vec![0u64; state_count.div_ceil(u64::BITS as usize)];
        for state_id in state_ids {
            let index = usize::from(state_id);
            if index < state_count {
                words[index >> 6] |= 1u64 << (index & 63);
            }
        }
        Self {
            words: words.into_boxed_slice(),
        }
    }

    fn build(experience: &BlockExperienceConfig) -> Result<Self> {
        let state_count = Block::total_state_count() as usize;
        let mut eligible = Vec::new();
        for (id, _) in experience.iter_herbalism() {
            if RegistryKey::new(id).vanilla() == Some("bee_nest") {
                continue;
            }
            let Some(block) = Block::of(id) else {
                continue;
            };
            if super::minimum_harvest_age(id).is_some() {
                for state in block.get_states() {
                    if super::is_harvestable(id, &state.get_properties()) {
                        eligible.push(state.id);
                    }
                }
            } else {
                eligible.extend(block.state_ids);
            }
        }
        Ok(Self::from_state_ids(state_count, eligible))
    }

    #[inline]
    fn contains(&self, state_id: u16) -> bool {
        let index = usize::from(state_id);
        self.words
            .get(index >> 6)
            .is_some_and(|word| (word & (1u64 << (index & 63))) != 0)
    }
}

/// Precomputes block-state IDs eligible for Herbalism double/triple drops.
pub(crate) fn initialize(experience: &BlockExperienceConfig) -> Result<()> {
    let table = HerbalismDropTable::build(experience)?;
    let _ = HERBALISM_DROP_STATES.set(table);
    Ok(())
}

/// Reports whether `state_id` belongs to an eligible Herbalism block (mature for ageable crops).
#[inline]
pub(crate) fn can_multiply_state_id(state_id: u16) -> bool {
    HERBALISM_DROP_STATES
        .get()
        .is_some_and(|table| table.contains(state_id))
}

/// Linear Double Drops chance in `[0.0, 1.0]` for the given Herbalism level.
pub(crate) fn double_chance(config: &DoubleDropsConfig, level: u32) -> f64 {
    if level == 0 || config.max_level == 0 {
        return 0.0;
    }
    let ratio = f64::from(level.min(config.max_level)) / f64::from(config.max_level);
    (ratio * config.max_chance).clamp(0.0, 1.0)
}

/// Rolls the drop multiplier for `player` using their Herbalism level and Green Terra state.
pub(crate) fn roll(config: &DoubleDropsConfig, player: &Player) -> Result<DropMultiplier> {
    let level = SkillManager::get_level(player, SkillType::Herbalism)?;
    let green_terra = active_ability_manager::is_active(player_uuid(player), AbilityId::GreenTerra);
    Ok(roll_for_level(
        config,
        level,
        green_terra,
        fastrand::f64(),
        fastrand::f64(),
    ))
}

// FIXME(pumpkin-upstream): Block-break Herbalism double drops and Green Terra triple
// drops call this from `BlockDropItemEvent`, which is unfinished upstream, so they do
// not take effect when breaking blocks yet (right-click harvests use
// `PlayerHarvestBlockEvent` via `roll`).
/// Rolls the drop multiplier given a pre-fetched Herbalism level and Green Terra active flag.
pub(crate) fn roll_with_level(
    config: &DoubleDropsConfig,
    level: u32,
    green_terra_active: bool,
) -> DropMultiplier {
    roll_for_level(
        config,
        level,
        green_terra_active,
        fastrand::f64(),
        fastrand::f64(),
    )
}

fn roll_for_level(
    config: &DoubleDropsConfig,
    level: u32,
    green_terra_active: bool,
    triple_draw: f64,
    double_draw: f64,
) -> DropMultiplier {
    if green_terra_active && triple_draw < config.green_terra_triple_chance {
        return DropMultiplier::Triple;
    }
    if double_draw < double_chance(config, level) {
        DropMultiplier::Double
    } else {
        DropMultiplier::Normal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_double_chance_linearly_and_caps_at_max_level() {
        let config = DoubleDropsConfig::default();
        assert_eq!(double_chance(&config, 0), 0.0);
        assert!((double_chance(&config, 1) - 0.01).abs() < 1e-12);
        assert!((double_chance(&config, 50) - 0.50).abs() < 1e-12);
        assert!((double_chance(&config, 100) - 1.0).abs() < 1e-12);
        assert!((double_chance(&config, 200) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn green_terra_grants_triple_and_falls_back_to_double_when_configured_partial() {
        let full = DoubleDropsConfig::default();
        assert_eq!(
            roll_for_level(&full, 0, true, 0.99, 0.99),
            DropMultiplier::Triple
        );
        assert_eq!(
            roll_for_level(&full, 50, false, 0.0, 0.49),
            DropMultiplier::Double
        );
        assert_eq!(
            roll_for_level(&full, 50, false, 0.0, 0.50),
            DropMultiplier::Normal
        );

        let partial = DoubleDropsConfig {
            max_chance: 1.0,
            max_level: 100,
            green_terra_triple_chance: 0.5,
        };
        assert_eq!(
            roll_for_level(&partial, 80, true, 0.49, 0.99),
            DropMultiplier::Triple
        );
        assert_eq!(
            roll_for_level(&partial, 80, true, 0.50, 0.79),
            DropMultiplier::Double
        );
        assert_eq!(
            roll_for_level(&partial, 80, true, 0.50, 0.80),
            DropMultiplier::Normal
        );
    }

    #[test]
    fn drop_table_matches_only_recorded_in_bounds_states() {
        let table = HerbalismDropTable::from_state_ids(130, [0, 63, 64, 129, 130, 500]);
        for expected in [0, 63, 64, 129] {
            assert!(table.contains(expected), "{expected}");
        }
        for unexpected in [1, 62, 65, 128, 130, 500, u16::MAX] {
            assert!(!table.contains(unexpected), "{unexpected}");
        }
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_herbalism_double_drops() {
        use std::hint::black_box;
        use std::time::Instant;

        // ~400 eligible Herbalism block states inside a 28,000-state Minecraft table.
        let eligible_states: Vec<u16> = (0u16..400).map(|i| 500 + i * 7).collect();
        let table = HerbalismDropTable::from_state_ids(28_000, eligible_states.iter().copied());
        let config = DoubleDropsConfig::default();

        let t_bitset = Instant::now();
        let mut hits = 0usize;
        for i in 0u32..200_000 {
            let state_id = if i % 5 == 0 {
                eligible_states[(i as usize) % eligible_states.len()]
            } else {
                ((i * 19) % 28_000) as u16
            };
            if table.contains(state_id) {
                hits += 1;
            }
        }
        black_box(hits);
        let bitset_elapsed = t_bitset.elapsed();

        let t_roll = Instant::now();
        let mut multiplied = 0usize;
        for i in 0u32..100_000 {
            let level = (i % 100) + 1;
            let green_terra = i % 5 == 0;
            if roll_with_level(&config, level, green_terra) != DropMultiplier::Normal {
                multiplied += 1;
            }
        }
        black_box(multiplied);
        let roll_elapsed = t_roll.elapsed();

        println!(
            "[BENCH] herbalism_double_drops_300ccu: 200k_bitset={:?}, 100k_roll={:?} (multiplied={})",
            bitset_elapsed, roll_elapsed, multiplied
        );
    }
}
