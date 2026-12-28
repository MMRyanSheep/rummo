use std::num::NonZeroU16;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use pumpkin_plugin_api::common::{BlockPos, GameMode, Hand};
use pumpkin_plugin_api::scheduler::schedule_delayed_task;
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::wit::pumpkin::plugin::sounds::SoundCategory;
use pumpkin_plugin_api::world::BlockFlags;
use pumpkin_plugin_api::{Block, ItemStack, Player, Result, Server, World};

use super::config::GreenThumbConfig;
use crate::abilities::ability_manager::AbilityId;
use crate::abilities::active_ability_manager;
use crate::i18n;
use crate::skills::skill_manager::{SkillManager, SkillType, player_uuid};
use crate::vanilla_key;

const MOSS_PLACE_SOUND: &str = "minecraft:block.moss.place";
const GRASS_PLACE_SOUND: &str = "minecraft:block.grass.place";
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

const REPLANT_CROPS: &[ReplantCrop] = &[
    ReplantCrop::Wheat,
    ReplantCrop::Carrots,
    ReplantCrop::Potatoes,
    ReplantCrop::Beetroots,
    ReplantCrop::NetherWart,
    ReplantCrop::Cocoa,
];

const BLOCK_CONVERSIONS: &[(&str, &str)] = &[
    ("dirt", "grass_block"),
    ("cobblestone", "mossy_cobblestone"),
    ("stone_bricks", "mossy_stone_bricks"),
    ("cobblestone_wall", "mossy_cobblestone_wall"),
    ("stone_brick_wall", "mossy_stone_brick_wall"),
];

static REPLANT_TABLE: OnceLock<ReplantTable> = OnceLock::new();
static BLOCK_CONVERT_TABLE: OnceLock<BlockConvertTable> = OnceLock::new();
static REPLANT_GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReplantCrop {
    Wheat,
    Carrots,
    Potatoes,
    Beetroots,
    NetherWart,
    Cocoa,
}

impl ReplantCrop {
    const fn block_id(self) -> &'static str {
        match self {
            Self::Wheat => "wheat",
            Self::Carrots => "carrots",
            Self::Potatoes => "potatoes",
            Self::Beetroots => "beetroots",
            Self::NetherWart => "nether_wart",
            Self::Cocoa => "cocoa",
        }
    }

    pub(crate) const fn seed_item(self) -> &'static str {
        match self {
            Self::Wheat => "minecraft:wheat_seeds",
            Self::Carrots => "minecraft:carrot",
            Self::Potatoes => "minecraft:potato",
            Self::Beetroots => "minecraft:beetroot_seeds",
            Self::NetherWart => "minecraft:nether_wart",
            Self::Cocoa => "minecraft:cocoa_beans",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CocoaFacing {
    North,
    South,
    West,
    East,
}

impl CocoaFacing {
    fn from_str(value: &str) -> Option<Self> {
        match value {
            "north" => Some(Self::North),
            "south" => Some(Self::South),
            "west" => Some(Self::West),
            "east" => Some(Self::East),
            _ => None,
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::North => "north",
            Self::South => "south",
            Self::West => "west",
            Self::East => "east",
        }
    }

    const fn support_offset(self) -> (i32, i32, i32) {
        match self {
            Self::North => (0, 0, -1),
            Self::South => (0, 0, 1),
            Self::West => (-1, 0, 0),
            Self::East => (1, 0, 0),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ReplantEntry {
    pub(crate) crop: ReplantCrop,
    pub(crate) replant_state_id: u16,
    pub(crate) facing: Option<CocoaFacing>,
}

struct ReplantTable {
    entries: Box<[Option<ReplantEntry>]>,
}

impl ReplantTable {
    fn build() -> Result<Self> {
        let state_count = Block::total_state_count() as usize;
        let mut entries = vec![None; state_count];

        for &crop in REPLANT_CROPS {
            let block_id = crop.block_id();
            let key = format!("minecraft:{block_id}");
            let Some(block) = Block::from_name(&key) else {
                continue;
            };
            let states: Vec<(u16, Vec<(String, String)>)> = block
                .get_states()
                .into_iter()
                .map(|state| (state.id, state.get_properties()))
                .collect();

            if crop == ReplantCrop::Cocoa {
                for &(state_id, ref props) in &states {
                    if !super::is_harvestable(block_id, props) {
                        continue;
                    }
                    let Some(facing) = prop_value(props, "facing").and_then(CocoaFacing::from_str)
                    else {
                        continue;
                    };
                    let Some(&(replant_state_id, _)) = states.iter().find(|(_, candidate)| {
                        prop_value(candidate, "age") == Some("0")
                            && prop_value(candidate, "facing") == Some(facing.as_str())
                    }) else {
                        continue;
                    };
                    if let Some(slot) = entries.get_mut(usize::from(state_id)) {
                        *slot = Some(ReplantEntry {
                            crop,
                            replant_state_id,
                            facing: Some(facing),
                        });
                    }
                }
            } else {
                let Some(&(replant_state_id, _)) = states
                    .iter()
                    .find(|(_, props)| prop_value(props, "age") == Some("0"))
                else {
                    continue;
                };
                for &(state_id, ref props) in &states {
                    if super::is_harvestable(block_id, props)
                        && let Some(slot) = entries.get_mut(usize::from(state_id))
                    {
                        *slot = Some(ReplantEntry {
                            crop,
                            replant_state_id,
                            facing: None,
                        });
                    }
                }
            }
        }

        Ok(Self {
            entries: entries.into_boxed_slice(),
        })
    }

    #[inline]
    fn get(&self, state_id: u16) -> Option<ReplantEntry> {
        self.entries.get(usize::from(state_id)).copied().flatten()
    }
}

struct BlockConvertTable {
    targets: Box<[Option<NonZeroU16>]>,
}

impl BlockConvertTable {
    fn build() -> Result<Self> {
        let state_count = Block::total_state_count() as usize;
        let mut targets = vec![None; state_count];

        for &(source_id, target_id) in BLOCK_CONVERSIONS {
            let Some(source) = Block::from_name(&format!("minecraft:{source_id}")) else {
                continue;
            };
            let Some(target) = Block::from_name(&format!("minecraft:{target_id}")) else {
                continue;
            };

            let target_states: Vec<(u16, Vec<(String, String)>)> = target
                .get_states()
                .into_iter()
                .map(|state| (state.id, state.get_properties()))
                .collect();

            for state in source.get_states() {
                let source_props = state.get_properties();
                let mapped_id = if source_props.is_empty() {
                    // For dirt -> grass_block (and solid cubes), pick the default non-snowy state.
                    target.default_state_id
                } else {
                    target_states
                        .iter()
                        .find(|(_, target_props)| same_properties(&source_props, target_props))
                        .map_or(target.default_state_id, |&(id, _)| id)
                };
                if let Some(slot) = targets.get_mut(usize::from(state.id)) {
                    *slot = NonZeroU16::new(mapped_id);
                }
            }
        }

        Ok(Self {
            targets: targets.into_boxed_slice(),
        })
    }

    #[inline]
    fn get(&self, state_id: u16) -> Option<u16> {
        self.targets
            .get(usize::from(state_id))
            .copied()
            .flatten()
            .map(NonZeroU16::get)
    }
}

fn prop_value<'a>(props: &'a [(String, String)], key: &str) -> Option<&'a str> {
    props
        .iter()
        .find_map(|(k, v)| (k == key).then_some(v.as_str()))
}

fn same_properties(a: &[(String, String)], b: &[(String, String)]) -> bool {
    a.len() == b.len()
        && a.iter()
            .all(|(key, value)| prop_value(b, key) == Some(value.as_str()))
}

/// Precomputes mature crop replant targets and block-state conversion tables.
pub(crate) fn initialize() -> Result<()> {
    let replant = ReplantTable::build()?;
    let _ = REPLANT_TABLE.set(replant);
    let convert = BlockConvertTable::build()?;
    let _ = BLOCK_CONVERT_TABLE.set(convert);
    Ok(())
}

/// Invalidates any in-flight 1-tick replant tasks on plugin unload.
pub(crate) fn clear() {
    REPLANT_GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// Looks up the mature-crop replant entry for a block state ID.
#[inline]
pub(crate) fn replant_entry(state_id: u16) -> Option<ReplantEntry> {
    REPLANT_TABLE.get()?.get(state_id)
}

/// Linear crop auto-replant chance in `[0.0, 1.0]`.
pub(crate) fn crop_chance(config: &GreenThumbConfig, level: u32) -> f64 {
    linear_chance(level, config.crop_max_level, config.crop_max_chance)
}

/// Linear block conversion chance in `[0.0, 1.0]`, overridden to `1.0` while Green Terra is active.
pub(crate) fn block_chance(config: &GreenThumbConfig, level: u32, green_terra_active: bool) -> f64 {
    if green_terra_active {
        return 1.0;
    }
    linear_chance(level, config.block_max_level, config.block_max_chance)
}

fn linear_chance(level: u32, max_level: u32, max_chance: f64) -> f64 {
    if level == 0 || max_level == 0 {
        return 0.0;
    }
    let ratio = f64::from(level.min(max_level)) / f64::from(max_level);
    (ratio * max_chance).clamp(0.0, 1.0)
}

// FIXME(pumpkin-upstream): Green Thumb crop auto-replanting is driven by
// `BlockDropItemEvent`, which is unfinished upstream, so it does not take effect in-game
// yet (right-click block conversion via `try_convert_block` is unaffected).
/// Rolls whether Green Thumb auto-replants a harvested mature crop at `level`.
pub(crate) fn roll_crop(config: &GreenThumbConfig, level: u32) -> bool {
    fastrand::f64() < crop_chance(config, level)
}

/// Attempts to consume 1 matching seed/crop item directly from `items`.
pub(crate) async fn consume_seed_from_drops(items: &mut Vec<ItemStack>, seed_item: &str) -> bool {
    let expected = vanilla_key(seed_item);
    for (index, stack) in items.iter().enumerate() {
        if vanilla_key(&stack.get_registry_key().await) == expected {
            let count = stack.get_count().await;
            if count > 1 {
                stack.set_count(count - 1).await;
            } else {
                items.remove(index);
            }
            return true;
        }
    }
    false
}

/// Fallback: attempts to consume 1 matching seed/crop item from the player's inventory or off-hand.
pub(crate) async fn consume_seed_from_inventory(player: &Player, seed_item: &str) -> bool {
    let inventory = player.get_inventory();
    if inventory
        .as_inventory()
        .remove_by_id(seed_item.to_owned(), 1)
        .await
        == 0
    {
        inventory.sync();
        return true;
    }
    if let Some(off_hand) = inventory.get_off_hand()
        && vanilla_key(&off_hand.get_registry_key().await) == vanilla_key(seed_item)
    {
        let count = off_hand.get_count().await;
        if count > 1 {
            off_hand.set_count(count - 1).await;
            inventory.set_off_hand(Some(off_hand)).await;
        } else {
            inventory.set_off_hand(None).await;
        }
        inventory.sync();
        return true;
    }
    false
}

// FIXME(pumpkin-upstream): Only called from `BlockDropItemEvent`, which is unfinished
// upstream, so scheduled crop replanting does not take effect in-game yet.
/// Schedules a 1-tick delayed task to replant a crop after Pumpkin finishes replacing the broken block with air.
pub(crate) fn schedule_replant(world_id: String, pos: BlockPos, entry: ReplantEntry) {
    let generation = REPLANT_GENERATION.load(Ordering::Relaxed);
    schedule_delayed_task(1, move |server| async move {
        if REPLANT_GENERATION.load(Ordering::Relaxed) != generation {
            return;
        }
        let Some(world) = server.get_world_by_name(&world_id) else {
            return;
        };
        if !world.get_block_state(pos).is_air {
            return;
        }
        if !has_valid_support(&world, pos, entry) {
            return;
        }
        let flags = BlockFlags::NOTIFY_NEIGHBORS | BlockFlags::NOTIFY_LISTENERS;
        world
            .set_block_state(pos, entry.replant_state_id, flags)
            .await;
    });
}

fn has_valid_support(world: &World, pos: BlockPos, entry: ReplantEntry) -> bool {
    match entry.crop {
        ReplantCrop::Wheat
        | ReplantCrop::Carrots
        | ReplantCrop::Potatoes
        | ReplantCrop::Beetroots => {
            let below = BlockPos {
                x: pos.x,
                y: pos.y - 1,
                z: pos.z,
            };
            is_valid_support_block(entry.crop, &world.get_block(below).name)
        }
        ReplantCrop::NetherWart => {
            let below = BlockPos {
                x: pos.x,
                y: pos.y - 1,
                z: pos.z,
            };
            is_valid_support_block(entry.crop, &world.get_block(below).name)
        }
        ReplantCrop::Cocoa => {
            let Some(facing) = entry.facing else {
                return false;
            };
            let (dx, dy, dz) = facing.support_offset();
            let support_pos = BlockPos {
                x: pos.x + dx,
                y: pos.y + dy,
                z: pos.z + dz,
            };
            is_valid_support_block(entry.crop, &world.get_block(support_pos).name)
        }
    }
}

fn is_valid_support_block(crop: ReplantCrop, support_block_name: &str) -> bool {
    match crop {
        ReplantCrop::Wheat
        | ReplantCrop::Carrots
        | ReplantCrop::Potatoes
        | ReplantCrop::Beetroots => vanilla_key(support_block_name) == Some("farmland"),
        ReplantCrop::NetherWart => vanilla_key(support_block_name) == Some("soul_sand"),
        ReplantCrop::Cocoa => matches!(
            vanilla_key(support_block_name),
            Some("jungle_log" | "stripped_jungle_log" | "jungle_wood" | "stripped_jungle_wood")
        ),
    }
}

/// Reports whether `block` can be converted by Green Thumb with wheat seeds.
pub(crate) fn is_convertible_block(block: &str) -> bool {
    matches!(
        vanilla_key(block),
        Some("dirt" | "cobblestone" | "stone_bricks" | "cobblestone_wall" | "stone_brick_wall")
    )
}

/// Handles right-clicking a convertible block while holding wheat seeds.
/// Returns `true` if Green Thumb handled the interaction.
pub(crate) async fn try_convert_block(
    server: &Server,
    player: &Player,
    hand: Hand,
    pos: BlockPos,
    block: &str,
    config: &GreenThumbConfig,
) -> bool {
    if !is_convertible_block(block) {
        return false;
    }
    let gamemode = player.get_gamemode();
    if !matches!(gamemode, GameMode::Survival | GameMode::Creative) {
        return false;
    }
    let Some(stack) = player.get_item_in_hand(hand) else {
        return false;
    };
    if vanilla_key(&stack.get_registry_key().await) != Some("wheat_seeds") {
        return false;
    }
    if !same_online_session(server, player) {
        return false;
    }

    let player_id = player_uuid(player);
    let level = match SkillManager::get_level_by_uuid(player_id, SkillType::Herbalism) {
        Ok(level) => level,
        Err(error) => {
            tracing::error!(%error, "Failed to read herbalism level for Green Thumb");
            return false;
        }
    };
    let green_terra = active_ability_manager::is_active(player_id, AbilityId::GreenTerra);
    let chance = block_chance(config, level, green_terra);
    if chance <= 0.0 {
        return false;
    }

    let world = player.get_world();
    let state_id = world.get_block_state_id(pos);
    let Some(target_state_id) = BLOCK_CONVERT_TABLE
        .get()
        .and_then(|table| table.get(state_id))
    else {
        return false;
    };

    if gamemode != GameMode::Creative && !consume_hand_item(player, hand, "wheat_seeds").await {
        return false;
    }
    if !same_online_session(server, player) {
        return false;
    }

    if fastrand::f64() < chance {
        if world.get_block_state_id(pos) != state_id {
            return true;
        }
        let flags = BlockFlags::NOTIFY_NEIGHBORS | BlockFlags::NOTIFY_LISTENERS;
        world.set_block_state(pos, target_state_id, flags).await;
        let center = (
            f64::from(pos.x) + 0.5,
            f64::from(pos.y) + 0.5,
            f64::from(pos.z) + 0.5,
        );
        let sound = if vanilla_key(block) == Some("dirt") {
            GRASS_PLACE_SOUND
        } else {
            MOSS_PLACE_SOUND
        };
        world.play_custom_sound(
            sound,
            SoundCategory::Blocks,
            center,
            SOUND_VOLUME,
            SOUND_PITCH,
        );
    } else {
        let messages = i18n::for_player(player);
        player.show_actionbar(TextComponent::text(
            messages.text("herbalism.green_thumb_failed"),
        ));
    }
    true
}

async fn consume_hand_item(player: &Player, hand: Hand, expected_id: &str) -> bool {
    let inventory = player.get_inventory();
    let Some(stack) = inventory.get_item_in_hand(hand) else {
        return false;
    };
    if vanilla_key(&stack.get_registry_key().await) != Some(expected_id) {
        return false;
    }
    let count = stack.get_count().await;
    if count == 0 {
        return false;
    }
    if count > 1 {
        stack.set_count(count - 1).await;
        inventory.set_item_in_hand(hand, Some(stack)).await;
    } else {
        inventory.set_item_in_hand(hand, None).await;
    }
    inventory.sync();
    true
}

fn same_online_session(server: &Server, player: &Player) -> bool {
    server
        .get_player_by_uuid(player.get_id())
        .is_some_and(|online| online.as_entity().get_id() == player.as_entity().get_id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_crop_and_block_chances_and_overrides_with_green_terra() {
        let config = GreenThumbConfig::default();
        assert_eq!(crop_chance(&config, 0), 0.0);
        assert!((crop_chance(&config, 25) - 0.25).abs() < 1e-12);
        assert!((crop_chance(&config, 100) - 1.0).abs() < 1e-12);
        assert!((crop_chance(&config, 200) - 1.0).abs() < 1e-12);

        assert_eq!(block_chance(&config, 0, false), 0.0);
        assert!((block_chance(&config, 40, false) - 0.40).abs() < 1e-12);
        assert_eq!(block_chance(&config, 0, true), 1.0);
        assert_eq!(block_chance(&config, 40, true), 1.0);
    }

    #[test]
    fn recognizes_convertible_blocks_and_valid_crop_supports() {
        for block in [
            "dirt",
            "minecraft:dirt",
            "minecraft:cobblestone",
            "minecraft:stone_bricks",
            "minecraft:cobblestone_wall",
            "minecraft:stone_brick_wall",
        ] {
            assert!(is_convertible_block(block), "{block}");
        }
        for block in [
            "minecraft:grass_block",
            "minecraft:mossy_cobblestone",
            "minecraft:stone",
            "custom:dirt",
        ] {
            assert!(!is_convertible_block(block), "{block}");
        }

        for crop in [
            ReplantCrop::Wheat,
            ReplantCrop::Carrots,
            ReplantCrop::Potatoes,
            ReplantCrop::Beetroots,
        ] {
            assert!(is_valid_support_block(crop, "minecraft:farmland"));
            assert!(!is_valid_support_block(crop, "minecraft:dirt"));
        }
        assert!(is_valid_support_block(
            ReplantCrop::NetherWart,
            "minecraft:soul_sand"
        ));
        assert!(!is_valid_support_block(
            ReplantCrop::NetherWart,
            "minecraft:netherrack"
        ));
        for wood in [
            "minecraft:jungle_log",
            "minecraft:stripped_jungle_log",
            "minecraft:jungle_wood",
            "minecraft:stripped_jungle_wood",
        ] {
            assert!(is_valid_support_block(ReplantCrop::Cocoa, wood), "{wood}");
        }
        assert!(!is_valid_support_block(
            ReplantCrop::Cocoa,
            "minecraft:oak_log"
        ));
    }

    #[test]
    fn maps_cocoa_facing_offsets_and_matches_property_sets() {
        assert_eq!(CocoaFacing::from_str("north"), Some(CocoaFacing::North));
        assert_eq!(CocoaFacing::North.support_offset(), (0, 0, -1));
        assert_eq!(CocoaFacing::South.support_offset(), (0, 0, 1));
        assert_eq!(CocoaFacing::West.support_offset(), (-1, 0, 0));
        assert_eq!(CocoaFacing::East.support_offset(), (1, 0, 0));

        let wall_a = vec![
            ("up".to_owned(), "true".to_owned()),
            ("waterlogged".to_owned(), "false".to_owned()),
        ];
        let wall_b = vec![
            ("waterlogged".to_owned(), "false".to_owned()),
            ("up".to_owned(), "true".to_owned()),
        ];
        let wall_c = vec![
            ("up".to_owned(), "false".to_owned()),
            ("waterlogged".to_owned(), "false".to_owned()),
        ];
        assert!(same_properties(&wall_a, &wall_b));
        assert!(!same_properties(&wall_a, &wall_c));
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_green_thumb_tables() {
        use std::hint::black_box;
        use std::time::Instant;

        let mut replant_entries = vec![None; 28_000];
        let mature_states = [1200u16, 1210, 1220, 1230, 1240, 1250];
        for (idx, &state_id) in mature_states.iter().enumerate() {
            replant_entries[usize::from(state_id)] = Some(ReplantEntry {
                crop: REPLANT_CROPS[idx],
                replant_state_id: state_id - 7,
                facing: (REPLANT_CROPS[idx] == ReplantCrop::Cocoa).then_some(CocoaFacing::North),
            });
        }
        let replant_table = ReplantTable {
            entries: replant_entries.into_boxed_slice(),
        };

        let mut convert_targets = vec![None; 28_000];
        let convertible_states: Vec<u16> = (0u16..200).map(|i| 3000 + i * 3).collect();
        for &state_id in &convertible_states {
            convert_targets[usize::from(state_id)] = NonZeroU16::new(state_id + 1);
        }
        let convert_table = BlockConvertTable {
            targets: convert_targets.into_boxed_slice(),
        };
        let config = GreenThumbConfig::default();

        let t_replant = Instant::now();
        let mut replanted = 0usize;
        for i in 0u32..100_000 {
            let state_id = if i % 4 == 0 {
                mature_states[(i as usize) % mature_states.len()]
            } else {
                ((i * 17) % 28_000) as u16
            };
            if replant_table.get(state_id).is_some() && roll_crop(&config, (i % 100) + 1) {
                replanted += 1;
            }
        }
        black_box(replanted);
        let replant_elapsed = t_replant.elapsed();

        let blocks = [
            "minecraft:dirt",
            "minecraft:cobblestone",
            "minecraft:stone_bricks",
            "minecraft:stone",
            "minecraft:oak_planks",
            "minecraft:cobblestone_wall",
        ];
        let t_convert = Instant::now();
        let mut converted = 0usize;
        for i in 0u32..100_000 {
            let block = blocks[(i as usize) % blocks.len()];
            let state_id = convertible_states[(i as usize) % convertible_states.len()];
            if is_convertible_block(block)
                && convert_table.get(state_id).is_some()
                && block_chance(&config, (i % 100) + 1, i % 5 == 0) > 0.0
            {
                converted += 1;
            }
        }
        black_box(converted);
        let convert_elapsed = t_convert.elapsed();

        println!(
            "[BENCH] green_thumb_300ccu: 100k_replant_lookup+roll={:?}, 100k_convert_lookup={:?}",
            replant_elapsed, convert_elapsed
        );
    }
}
