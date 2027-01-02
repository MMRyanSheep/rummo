pub(crate) mod config;
pub(crate) mod double_drops;
pub(crate) mod green_thumb;
pub(crate) mod hylian_luck;
pub(crate) mod shroom_thumb;

use std::sync::OnceLock;

use pumpkin_plugin_api::common::Hand;
use pumpkin_plugin_api::inventory::{Inventory, PlayerInventory, SlotEditBatch, TransactionError};
use pumpkin_plugin_api::{Block, BlockTypeExt, ItemStack, Player, Result, Server};

use crate::keys::RegistryKey;
use crate::skills::block_experience::BlockExperienceConfig;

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
            let Some(block) = Block::of(crop) else {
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
pub(crate) fn minimum_harvest_age<'a>(block_id: impl Into<RegistryKey<'a>>) -> Option<u8> {
    match block_id.into().vanilla()? {
        "wheat" | "carrots" | "potatoes" => Some(7),
        "beetroots" | "nether_wart" => Some(3),
        "cocoa" | "sweet_berry_bush" => Some(2),
        _ => None,
    }
}

/// Reports whether a block with the given state properties is mature enough to award Herbalism XP.
pub(crate) fn is_harvestable<'a>(
    block_id: impl Into<RegistryKey<'a>>,
    properties: &[(String, String)],
) -> bool {
    let Some(min_age) = minimum_harvest_age(block_id) else {
        return true;
    };
    properties
        .iter()
        .any(|(key, value)| key == "age" && value.parse::<u8>().is_ok_and(|age| age >= min_age))
}

/// Normalized vanilla item ID without the `minecraft:` namespace prefix.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct VanillaItemId<'a>(&'a str);

impl<'a> VanillaItemId<'a> {
    fn parse(key: impl Into<RegistryKey<'a>>) -> Option<Self> {
        key.into().vanilla().map(Self)
    }

    fn as_str(self) -> &'a str {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ConsumeSource {
    MainHand,
    Storage,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CheckedConsume {
    Consumed,
    NotFound,
    Aborted,
}

async fn decrement_replacement(stack: &ItemStack, count: u8) -> Option<ItemStack> {
    if count > 1 {
        Some(stack.with_count(count - 1).await)
    } else {
        None
    }
}

async fn match_stack(stack: ItemStack, expected: VanillaItemId<'_>) -> Option<(ItemStack, u8)> {
    if RegistryKey::new(&stack.get_registry_key().await).vanilla() != Some(expected.as_str()) {
        return None;
    }
    let count = stack.get_count().await;
    (count > 0).then_some((stack, count))
}

/// Reads `slot` if it holds a non-empty stack matching `expected`.
async fn read_matching_slot(
    storage: &Inventory,
    slot: u32,
    expected: VanillaItemId<'_>,
) -> Option<(ItemStack, u8)> {
    match_stack(storage.get_item(slot)?, expected).await
}

/// Finds the first matching non-empty stack in main storage (`0..36`) via host-side slot lookup.
async fn find_matching_storage_slot(
    storage: &Inventory,
    expected: VanillaItemId<'_>,
    exclude_slot: Option<u32>,
) -> Option<(u32, ItemStack, u8)> {
    for slot in storage.all_slots_by_id(expected.as_str()) {
        if slot >= STORAGE_SLOT_COUNT || exclude_slot == Some(slot) {
            continue;
        }
        if let Some((stack, count)) = read_matching_slot(storage, slot, expected).await {
            return Some((slot, stack, count));
        }
    }
    None
}

async fn consume_checked_inner(
    inventory: &PlayerInventory,
    source: ConsumeSource,
    expected: VanillaItemId<'_>,
    capture_refund: bool,
) -> (CheckedConsume, Option<ItemStack>) {
    let storage = inventory.as_inventory();
    for _ in 0..MAX_CONSUME_ATTEMPTS {
        let located = match source {
            ConsumeSource::MainHand => {
                let slot = u32::from(inventory.get_selected_slot());
                read_matching_slot(&storage, slot, expected)
                    .await
                    .map(|(stack, count)| (slot, stack, count))
            }
            ConsumeSource::Storage => find_matching_storage_slot(&storage, expected, None).await,
        };
        let Some((slot, expected_stack, count)) = located else {
            return (CheckedConsume::NotFound, None);
        };
        let refund = if capture_refund {
            Some(expected_stack.with_count(1).await)
        } else {
            None
        };
        let replacement = decrement_replacement(&expected_stack, count).await;
        match SlotEditBatch::new()
            .replace(slot, Some(expected_stack), replacement)
            .commit(&storage)
            .await
        {
            Ok(()) => return (CheckedConsume::Consumed, refund),
            Err(TransactionError::Mismatch) => continue,
            Err(_) => return (CheckedConsume::Aborted, None),
        }
    }
    (CheckedConsume::Aborted, None)
}

/// Atomically consumes 1 matching item from `source` (`0..36`) using `apply_checked`.
async fn consume_checked(
    inventory: &PlayerInventory,
    source: ConsumeSource,
    expected: VanillaItemId<'_>,
) -> CheckedConsume {
    consume_checked_inner(inventory, source, expected, false)
        .await
        .0
}

/// Atomically consumes 1 matching item from `source` (`0..36`) and returns a 1-item snapshot
/// preserving components for refunding if a follow-up off-hand operation fails.
async fn consume_checked_with_refund(
    inventory: &PlayerInventory,
    source: ConsumeSource,
    expected: VanillaItemId<'_>,
) -> Option<ItemStack> {
    consume_checked_inner(inventory, source, expected, true)
        .await
        .1
}

/// Consumes 1 matching item from the player's off-hand slot.
///
/// Pumpkin 0.3's `Inventory::apply_checked` only addresses the 36 main storage slots (`0..36`),
/// not the off-hand equipment slot (`40`), so off-hand updates remain on `PlayerInventory`.
async fn consume_off_hand(inventory: &PlayerInventory, expected: VanillaItemId<'_>) -> bool {
    let Some(stack) = inventory.get_off_hand() else {
        return false;
    };
    let Some((stack, count)) = match_stack(stack, expected).await else {
        return false;
    };
    let replacement = decrement_replacement(&stack, count).await;
    inventory.set_item_in_hand(Hand::Left, replacement).await;
    true
}

/// Reports whether the player's off-hand holds a non-empty stack matching `expected`.
async fn has_off_hand_item(inventory: &PlayerInventory, expected: VanillaItemId<'_>) -> bool {
    let Some(stack) = inventory.get_off_hand() else {
        return false;
    };
    match_stack(stack, expected).await.is_some()
}

/// Reports whether `player` still matches the currently online entity for that UUID.
fn same_online_session(server: &Server, player: &Player) -> bool {
    server
        .get_player_by_uuid(player.get_id())
        .is_some_and(|online| online.as_entity().get_id() == player.as_entity().get_id())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn age_props(age: &str) -> Vec<(String, String)> {
        vec![("age".to_owned(), age.to_owned())]
    }

    #[test]
    fn parses_vanilla_item_ids_and_rejects_custom_namespaces() {
        assert_eq!(
            VanillaItemId::parse("wheat_seeds").map(VanillaItemId::as_str),
            Some("wheat_seeds")
        );
        assert_eq!(
            VanillaItemId::parse("minecraft:wheat_seeds").map(VanillaItemId::as_str),
            Some("wheat_seeds")
        );
        assert_eq!(VanillaItemId::parse("custom:wheat_seeds"), None);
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
            "custom:wheat",
        ] {
            assert_eq!(minimum_harvest_age(block), None, "{block}");
            assert!(is_harvestable(block, &[]), "{block}");
            assert!(is_harvestable(block, &age_props("0")), "{block}");
        }

        assert_eq!(minimum_harvest_age("minecraft:wheat"), Some(7));
        assert!(!is_harvestable("minecraft:wheat", &age_props("6")));
        assert!(is_harvestable("minecraft:wheat", &age_props("7")));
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
