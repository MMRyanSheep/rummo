pub(crate) mod config;
pub(crate) mod double_drops;
pub(crate) mod green_thumb;
pub(crate) mod hylian_luck;
pub(crate) mod shroom_thumb;

use std::sync::OnceLock;

use pumpkin_plugin_api::common::Hand;
use pumpkin_plugin_api::inventory::{Inventory, PlayerInventory, SlotEditBatch, TransactionError};
use pumpkin_plugin_api::{Block, ItemStack, Result};

use crate::skills::block_experience::BlockExperienceConfig;
use crate::vanilla_key;

const STORAGE_SLOT_COUNT: u32 = 36;
const MAX_CONSUME_ATTEMPTS: usize = 2;

const AGEABLE_CROPS: &[&str] = &[
    "wheat",
    "carrots",
    "potatoes",
    "beetroots",
    "nether_wart",
    "cocoa",
    "sweet_berry_bush",
];

static MATURE_CROP_STATES: OnceLock<MatureCropTable> = OnceLock::new();

struct MatureCropTable {
    words: Box<[u64]>,
}

impl MatureCropTable {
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

    fn build() -> Result<Self> {
        let state_count = Block::total_state_count() as usize;
        let mut mature = Vec::new();
        for &crop in AGEABLE_CROPS {
            let key = format!("minecraft:{crop}");
            let Some(block) = Block::from_name(&key) else {
                continue;
            };
            for state in block.get_states() {
                if is_harvestable(crop, &state.get_properties()) {
                    mature.push(state.id);
                }
            }
        }
        Ok(Self::from_state_ids(state_count, mature))
    }

    #[inline]
    fn contains(&self, state_id: u16) -> bool {
        let index = usize::from(state_id);
        self.words
            .get(index >> 6)
            .is_some_and(|word| (word & (1u64 << (index & 63))) != 0)
    }
}

/// Precomputes Herbalism block-state lookup tables for O(1) harvest, drop, replant, and conversion checks.
pub(crate) fn initialize(experience: &BlockExperienceConfig) -> Result<()> {
    let table = MatureCropTable::build()?;
    let _ = MATURE_CROP_STATES.set(table);
    double_drops::initialize(experience)?;
    green_thumb::initialize()?;
    Ok(())
}

/// Clears runtime Herbalism task state on plugin unload.
pub(crate) fn clear() {
    green_thumb::clear();
}

/// Reports whether `state_id` belongs to a mature ageable crop.
#[inline]
pub(crate) fn is_mature_crop_state_id(state_id: u16) -> Option<bool> {
    MATURE_CROP_STATES
        .get()
        .map(|table| table.contains(state_id))
}

/// Minimum `age` block-state property required before a crop awards Herbalism experience.
pub(crate) fn minimum_harvest_age(block_id: &str) -> Option<u8> {
    match block_id {
        "wheat" | "carrots" | "potatoes" => Some(7),
        "beetroots" | "nether_wart" => Some(3),
        "cocoa" | "sweet_berry_bush" => Some(2),
        _ => None,
    }
}

/// Reports whether a block with the given state properties is mature enough to award Herbalism XP.
pub(crate) fn is_harvestable(block_id: &str, properties: &[(String, String)]) -> bool {
    let Some(min_age) = minimum_harvest_age(block_id) else {
        return true;
    };
    properties
        .iter()
        .any(|(key, value)| key == "age" && value.parse::<u8>().is_ok_and(|age| age >= min_age))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CheckedConsume {
    Consumed,
    NotFound,
    Aborted,
}

pub(crate) async fn decrement_replacement(stack: &ItemStack, count: u8) -> Option<ItemStack> {
    if count > 1 {
        Some(stack.with_count(count - 1).await)
    } else {
        None
    }
}

pub(super) async fn read_matching_slot(
    storage: &Inventory,
    slot: u32,
    expected_id: &str,
) -> Option<(ItemStack, u8)> {
    let stack = storage.get_item(slot)?;
    if vanilla_key(&stack.get_registry_key().await) != Some(expected_id) {
        return None;
    }
    let count = stack.get_count().await;
    (count > 0).then_some((stack, count))
}

pub(super) async fn find_matching_storage_slot(
    storage: &Inventory,
    expected_id: &str,
    exclude_slot: Option<u32>,
) -> Option<(u32, ItemStack, u8)> {
    let expected_id = vanilla_key(expected_id)?;
    for slot in storage.all_slots_by_id(expected_id) {
        if slot >= STORAGE_SLOT_COUNT || exclude_slot == Some(slot) {
            continue;
        }
        if let Some((stack, count)) = read_matching_slot(storage, slot, expected_id).await {
            return Some((slot, stack, count));
        }
    }
    None
}

/// Atomically consumes 1 matching item from the player's selected hotbar slot using `apply_checked`.
pub(super) async fn consume_main_hand_checked(
    inventory: &PlayerInventory,
    expected_id: &str,
) -> bool {
    let Some(expected_id) = vanilla_key(expected_id) else {
        return false;
    };
    let storage = inventory.as_inventory();
    for _ in 0..MAX_CONSUME_ATTEMPTS {
        let slot = u32::from(inventory.get_selected_slot());
        let Some((expected, count)) = read_matching_slot(&storage, slot, expected_id).await else {
            return false;
        };
        let replacement = decrement_replacement(&expected, count).await;
        match SlotEditBatch::new()
            .replace(slot, Some(expected), replacement)
            .commit(&storage)
            .await
        {
            Ok(()) => return true,
            Err(TransactionError::Mismatch) => continue,
            Err(_) => return false,
        }
    }
    false
}

/// Atomically consumes 1 matching item from the player's selected hotbar slot and returns a
/// 1-item snapshot suitable for refunding if a follow-up off-hand operation fails.
pub(super) async fn consume_main_hand_checked_with_refund(
    inventory: &PlayerInventory,
    expected_id: &str,
) -> Option<ItemStack> {
    let expected_id = vanilla_key(expected_id)?;
    let storage = inventory.as_inventory();
    for _ in 0..MAX_CONSUME_ATTEMPTS {
        let slot = u32::from(inventory.get_selected_slot());
        let (expected, count) = read_matching_slot(&storage, slot, expected_id).await?;
        let refund = expected.with_count(1).await;
        let replacement = decrement_replacement(&expected, count).await;
        match SlotEditBatch::new()
            .replace(slot, Some(expected), replacement)
            .commit(&storage)
            .await
        {
            Ok(()) => return Some(refund),
            Err(TransactionError::Mismatch) => continue,
            Err(_) => return None,
        }
    }
    None
}

/// Atomically consumes 1 matching item from the player's 36-slot main storage using `apply_checked`.
pub(crate) async fn consume_storage_item_checked(
    inventory: &PlayerInventory,
    expected_id: &str,
) -> CheckedConsume {
    let storage = inventory.as_inventory();
    for _ in 0..MAX_CONSUME_ATTEMPTS {
        let Some((slot, expected, count)) =
            find_matching_storage_slot(&storage, expected_id, None).await
        else {
            return CheckedConsume::NotFound;
        };
        let replacement = decrement_replacement(&expected, count).await;
        match SlotEditBatch::new()
            .replace(slot, Some(expected), replacement)
            .commit(&storage)
            .await
        {
            Ok(()) => return CheckedConsume::Consumed,
            Err(TransactionError::Mismatch) => continue,
            Err(_) => return CheckedConsume::Aborted,
        }
    }
    CheckedConsume::Aborted
}

/// Atomically consumes 1 matching item from main storage (0..36) and returns a 1-item snapshot
/// preserving components for refunding if a paired off-hand consumption fails.
pub(crate) async fn consume_storage_item_checked_with_refund(
    inventory: &PlayerInventory,
    expected_id: &str,
) -> Option<ItemStack> {
    let storage = inventory.as_inventory();
    for _ in 0..MAX_CONSUME_ATTEMPTS {
        let (slot, expected, count) =
            find_matching_storage_slot(&storage, expected_id, None).await?;
        let refund = expected.with_count(1).await;
        let replacement = decrement_replacement(&expected, count).await;
        match SlotEditBatch::new()
            .replace(slot, Some(expected), replacement)
            .commit(&storage)
            .await
        {
            Ok(()) => return Some(refund),
            Err(TransactionError::Mismatch) => continue,
            Err(_) => return None,
        }
    }
    None
}

/// Consumes 1 matching item from the player's off-hand slot.
///
/// Pumpkin 0.3's `Inventory::apply_checked` only addresses the 36 main storage slots (`0..36`),
/// not the off-hand equipment slot (`40`), so off-hand updates remain on `PlayerInventory`.
pub(crate) async fn consume_off_hand(inventory: &PlayerInventory, expected_id: &str) -> bool {
    let Some(stack) = inventory.get_off_hand() else {
        return false;
    };
    if vanilla_key(&stack.get_registry_key().await) != Some(expected_id) {
        return false;
    }
    let count = stack.get_count().await;
    if count == 0 {
        return false;
    }
    let replacement = decrement_replacement(&stack, count).await;
    inventory.set_item_in_hand(Hand::Left, replacement).await;
    true
}

pub(crate) async fn has_off_hand_item(inventory: &PlayerInventory, expected_id: &str) -> bool {
    let Some(stack) = inventory.get_off_hand() else {
        return false;
    };
    vanilla_key(&stack.get_registry_key().await) == Some(expected_id) && stack.get_count().await > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn age_props(age: &str) -> Vec<(String, String)> {
        vec![("age".to_owned(), age.to_owned())]
    }

    #[test]
    fn requires_mature_age_for_crops_and_berries() {
        for crop in ["wheat", "carrots", "potatoes"] {
            assert_eq!(minimum_harvest_age(crop), Some(7), "{crop}");
            assert!(!is_harvestable(crop, &age_props("0")), "{crop}");
            assert!(!is_harvestable(crop, &age_props("6")), "{crop}");
            assert!(is_harvestable(crop, &age_props("7")), "{crop}");
            assert!(!is_harvestable(crop, &[]), "{crop}");
        }

        for crop in ["beetroots", "nether_wart"] {
            assert_eq!(minimum_harvest_age(crop), Some(3), "{crop}");
            assert!(!is_harvestable(crop, &age_props("2")), "{crop}");
            assert!(is_harvestable(crop, &age_props("3")), "{crop}");
        }

        assert_eq!(minimum_harvest_age("cocoa"), Some(2));
        assert!(!is_harvestable("cocoa", &age_props("1")));
        assert!(is_harvestable(
            "cocoa",
            &[
                ("facing".to_owned(), "north".to_owned()),
                ("age".to_owned(), "2".to_owned()),
            ]
        ));

        assert_eq!(minimum_harvest_age("sweet_berry_bush"), Some(2));
        assert!(!is_harvestable("sweet_berry_bush", &age_props("0")));
        assert!(!is_harvestable("sweet_berry_bush", &age_props("1")));
        assert!(is_harvestable("sweet_berry_bush", &age_props("2")));
        assert!(is_harvestable("sweet_berry_bush", &age_props("3")));
    }

    #[test]
    fn treats_non_ageable_herbalism_blocks_as_harvestable() {
        for block in [
            "torchflower",
            "sugar_cane",
            "cactus",
            "dandelion",
            "shroomlight",
            "horn_coral",
            "bee_nest",
            "kelp",
        ] {
            assert_eq!(minimum_harvest_age(block), None, "{block}");
            assert!(is_harvestable(block, &[]), "{block}");
            assert!(is_harvestable(block, &age_props("0")), "{block}");
        }
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_herbalism_hot_paths() {
        use std::hint::black_box;
        use std::time::Instant;

        let mature_states: Vec<u16> = (0u16..32).map(|i| 1000 + i * 11).collect();
        let mature_table = MatureCropTable::from_state_ids(28_000, mature_states.iter().copied());
        let hylian_config = config::HylianLuckConfig::default();
        let shroom_config = config::ShroomThumbConfig::default();

        let t_mature = Instant::now();
        let mut mature_hits = 0usize;
        for i in 0u32..200_000 {
            let state_id = if i % 4 == 0 {
                mature_states[(i as usize) % mature_states.len()]
            } else {
                ((i * 17) % 28_000) as u16
            };
            if mature_table.contains(state_id) {
                mature_hits += 1;
            }
        }
        black_box(mature_hits);
        let mature_elapsed = t_mature.elapsed();

        let break_blocks = [
            "stone",
            "deepslate",
            "dirt",
            "short_grass",
            "poppy",
            "oak_log",
            "wheat",
            "potted_poppy",
            "fern",
            "dandelion",
        ];
        let t_hylian = Instant::now();
        let mut hylian_drops = 0usize;
        for i in 0u32..100_000 {
            let block = break_blocks[(i as usize) % break_blocks.len()];
            if hylian_luck::matches_enabled_block(&hylian_config, block)
                && hylian_luck::roll_bonus_drop(&hylian_config, block, (i % 100) + 1).is_some()
            {
                hylian_drops += 1;
            }
        }
        black_box(hylian_drops);
        let hylian_elapsed = t_hylian.elapsed();

        let soil_blocks = [
            "minecraft:dirt",
            "minecraft:grass_block",
            "minecraft:coarse_dirt",
            "minecraft:stone",
            "minecraft:mycelium",
        ];
        let t_shroom = Instant::now();
        let mut shroom_sum = 0.0f64;
        for i in 0u32..50_000 {
            let block = soil_blocks[(i as usize) % soil_blocks.len()];
            if shroom_thumb::is_convertible_block(block) {
                shroom_sum += shroom_thumb::chance(&shroom_config, (i % 100) + 1);
            }
        }
        black_box(shroom_sum);
        let shroom_elapsed = t_shroom.elapsed();

        println!(
            "[BENCH] herbalism_hot_300ccu: 200k_mature_bitset={:?}, 100k_hylian_luck={:?}, 50k_shroom_thumb={:?}",
            mature_elapsed, hylian_elapsed, shroom_elapsed
        );
    }
}
