use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::task::Poll;

use pumpkin_plugin_api::common::{BlockPos, Hand};
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::world::{BlockFlags, Chunk};
use pumpkin_plugin_api::{Block, BlockTypeExt, ItemStack, Player, Result as PluginResult, World};

use crate::abilities::ability_manager::AbilityId;
use crate::abilities::active_ability_manager;
use crate::fast_hash::FxHashSet;
use crate::i18n;
use crate::skills::axes::is_axe;
use crate::skills::skill_manager::player_uuid;

const MAX_FELL_BLOCKS: usize = 256;
const MAX_HORIZONTAL_RADIUS: i32 = 12;
const MIN_DY: i32 = -32;
const MAX_DY: i32 = 95;
const HORIZONTAL_SPAN: usize = (MAX_HORIZONTAL_RADIUS * 2 + 1) as usize;
const VERTICAL_SPAN: usize = (MAX_DY - MIN_DY + 1) as usize;
const VISITED_BITS: usize = HORIZONTAL_SPAN * HORIZONTAL_SPAN * VERTICAL_SPAN;
const VISITED_WORDS: usize = VISITED_BITS.div_ceil(u64::BITS as usize);
const CHUNK_CACHE_CAPACITY: usize = 9;
const FELL_BATCH_SIZE: usize = 16;
const LOG_MAX_STACK_SIZE: u16 = 64;
const VISITED_POOL_MAX: usize = 2;

const TAG_EMPTY: u8 = 0;
const TAG_WOOD_BASE: u8 = 1;
const TAG_CANOPY_BASE: u8 = 0x40;
const TAG_CANOPY_SHROOMLIGHT: u8 = TAG_CANOPY_BASE + TREE_SPECIES_COUNT as u8;
const TAG_WATERLOGGED_FLAG: u8 = 0x80;

const TREE_SPECIES_COUNT: usize = 11;
const WOOD_KIND_COUNT: usize = 23;

type ClaimedBlockKey = (Arc<str>, GridPos);
type ClaimedBlockSet = FxHashSet<ClaimedBlockKey>;

static BLOCK_TABLE: OnceLock<TreeBlockTable> = OnceLock::new();
static CLAIMED_BLOCKS: LazyLock<Mutex<ClaimedBlockSet>> =
    LazyLock::new(|| Mutex::new(FxHashSet::default()));
static VISITED_POOL: LazyLock<Mutex<Vec<VisitedGrid>>> = LazyLock::new(|| Mutex::new(Vec::new()));

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
enum TreeSpecies {
    Oak = 0,
    Spruce = 1,
    Birch = 2,
    Jungle = 3,
    Acacia = 4,
    DarkOak = 5,
    Cherry = 6,
    Mangrove = 7,
    PaleOak = 8,
    Crimson = 9,
    Warped = 10,
}

impl TreeSpecies {
    const ALL: [Self; TREE_SPECIES_COUNT] = [
        Self::Oak,
        Self::Spruce,
        Self::Birch,
        Self::Jungle,
        Self::Acacia,
        Self::DarkOak,
        Self::Cherry,
        Self::Mangrove,
        Self::PaleOak,
        Self::Crimson,
        Self::Warped,
    ];

    fn from_index(index: u8) -> Option<Self> {
        Self::ALL.get(usize::from(index)).copied()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum WoodKind {
    OakLog = 0,
    OakWood = 1,
    SpruceLog = 2,
    SpruceWood = 3,
    BirchLog = 4,
    BirchWood = 5,
    JungleLog = 6,
    JungleWood = 7,
    AcaciaLog = 8,
    AcaciaWood = 9,
    DarkOakLog = 10,
    DarkOakWood = 11,
    CherryLog = 12,
    CherryWood = 13,
    MangroveLog = 14,
    MangroveWood = 15,
    MangroveRoots = 16,
    PaleOakLog = 17,
    PaleOakWood = 18,
    CrimsonStem = 19,
    CrimsonHyphae = 20,
    WarpedStem = 21,
    WarpedHyphae = 22,
}

impl WoodKind {
    const ALL: [Self; WOOD_KIND_COUNT] = [
        Self::OakLog,
        Self::OakWood,
        Self::SpruceLog,
        Self::SpruceWood,
        Self::BirchLog,
        Self::BirchWood,
        Self::JungleLog,
        Self::JungleWood,
        Self::AcaciaLog,
        Self::AcaciaWood,
        Self::DarkOakLog,
        Self::DarkOakWood,
        Self::CherryLog,
        Self::CherryWood,
        Self::MangroveLog,
        Self::MangroveWood,
        Self::MangroveRoots,
        Self::PaleOakLog,
        Self::PaleOakWood,
        Self::CrimsonStem,
        Self::CrimsonHyphae,
        Self::WarpedStem,
        Self::WarpedHyphae,
    ];

    fn from_index(index: u8) -> Option<Self> {
        Self::ALL.get(usize::from(index)).copied()
    }

    const fn species(self) -> TreeSpecies {
        match self {
            Self::OakLog | Self::OakWood => TreeSpecies::Oak,
            Self::SpruceLog | Self::SpruceWood => TreeSpecies::Spruce,
            Self::BirchLog | Self::BirchWood => TreeSpecies::Birch,
            Self::JungleLog | Self::JungleWood => TreeSpecies::Jungle,
            Self::AcaciaLog | Self::AcaciaWood => TreeSpecies::Acacia,
            Self::DarkOakLog | Self::DarkOakWood => TreeSpecies::DarkOak,
            Self::CherryLog | Self::CherryWood => TreeSpecies::Cherry,
            Self::MangroveLog | Self::MangroveWood | Self::MangroveRoots => TreeSpecies::Mangrove,
            Self::PaleOakLog | Self::PaleOakWood => TreeSpecies::PaleOak,
            Self::CrimsonStem | Self::CrimsonHyphae => TreeSpecies::Crimson,
            Self::WarpedStem | Self::WarpedHyphae => TreeSpecies::Warped,
        }
    }

    pub(crate) const fn item_key(self) -> &'static str {
        match self {
            Self::OakLog => "minecraft:oak_log",
            Self::OakWood => "minecraft:oak_wood",
            Self::SpruceLog => "minecraft:spruce_log",
            Self::SpruceWood => "minecraft:spruce_wood",
            Self::BirchLog => "minecraft:birch_log",
            Self::BirchWood => "minecraft:birch_wood",
            Self::JungleLog => "minecraft:jungle_log",
            Self::JungleWood => "minecraft:jungle_wood",
            Self::AcaciaLog => "minecraft:acacia_log",
            Self::AcaciaWood => "minecraft:acacia_wood",
            Self::DarkOakLog => "minecraft:dark_oak_log",
            Self::DarkOakWood => "minecraft:dark_oak_wood",
            Self::CherryLog => "minecraft:cherry_log",
            Self::CherryWood => "minecraft:cherry_wood",
            Self::MangroveLog => "minecraft:mangrove_log",
            Self::MangroveWood => "minecraft:mangrove_wood",
            Self::MangroveRoots => "minecraft:mangrove_roots",
            Self::PaleOakLog => "minecraft:pale_oak_log",
            Self::PaleOakWood => "minecraft:pale_oak_wood",
            Self::CrimsonStem => "minecraft:crimson_stem",
            Self::CrimsonHyphae => "minecraft:crimson_hyphae",
            Self::WarpedStem => "minecraft:warped_stem",
            Self::WarpedHyphae => "minecraft:warped_hyphae",
        }
    }
}

const OVERWORLD_LEAVES: &[(&str, TreeSpecies)] = &[
    ("minecraft:oak_leaves", TreeSpecies::Oak),
    ("minecraft:azalea_leaves", TreeSpecies::Oak),
    ("minecraft:flowering_azalea_leaves", TreeSpecies::Oak),
    ("minecraft:spruce_leaves", TreeSpecies::Spruce),
    ("minecraft:birch_leaves", TreeSpecies::Birch),
    ("minecraft:jungle_leaves", TreeSpecies::Jungle),
    ("minecraft:acacia_leaves", TreeSpecies::Acacia),
    ("minecraft:dark_oak_leaves", TreeSpecies::DarkOak),
    ("minecraft:cherry_leaves", TreeSpecies::Cherry),
    ("minecraft:mangrove_leaves", TreeSpecies::Mangrove),
    ("minecraft:pale_oak_leaves", TreeSpecies::PaleOak),
];

const NETHER_CANOPIES: &[(&str, u8)] = &[
    (
        "minecraft:nether_wart_block",
        TAG_CANOPY_BASE + TreeSpecies::Crimson as u8,
    ),
    (
        "minecraft:warped_wart_block",
        TAG_CANOPY_BASE + TreeSpecies::Warped as u8,
    ),
    ("minecraft:shroomlight", TAG_CANOPY_SHROOMLIGHT),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BlockClass {
    Empty,
    Wood { kind: WoodKind, waterlogged: bool },
    Canopy(TreeSpecies),
    Shroomlight,
}

impl BlockClass {
    fn from_tag(tag: u8) -> Self {
        if tag == TAG_EMPTY {
            return Self::Empty;
        }
        if tag == TAG_CANOPY_SHROOMLIGHT {
            return Self::Shroomlight;
        }
        let waterlogged = (tag & TAG_WATERLOGGED_FLAG) != 0;
        let base = tag & !TAG_WATERLOGGED_FLAG;
        if (TAG_WOOD_BASE..TAG_WOOD_BASE + WOOD_KIND_COUNT as u8).contains(&base) {
            return WoodKind::from_index(base - TAG_WOOD_BASE)
                .map_or(Self::Empty, |kind| Self::Wood { kind, waterlogged });
        }
        if !waterlogged && (TAG_CANOPY_BASE..TAG_CANOPY_SHROOMLIGHT).contains(&base) {
            return TreeSpecies::from_index(base - TAG_CANOPY_BASE)
                .map_or(Self::Empty, Self::Canopy);
        }
        Self::Empty
    }
}

struct TreeBlockTable {
    tags: Box<[u8]>,
    air_state_id: u16,
    water_state_id: u16,
}

impl TreeBlockTable {
    fn build() -> PluginResult<Self> {
        let state_count = Block::total_state_count() as usize;
        let mut tags = vec![TAG_EMPTY; state_count];

        let air_state_id = required_block("minecraft:air")?.default_state_id;
        let water_state_id = required_block("minecraft:water")?.default_state_id;

        for kind in WoodKind::ALL {
            let block = required_block(kind.item_key())?;
            let base_tag = TAG_WOOD_BASE + kind as u8;
            if kind == WoodKind::MangroveRoots {
                for state in Block::get_states_for_id(block.id) {
                    let waterlogged = state
                        .properties
                        .iter()
                        .any(|(key, value)| key == "waterlogged" && value == "true");
                    let tag = if waterlogged {
                        base_tag | TAG_WATERLOGGED_FLAG
                    } else {
                        base_tag
                    };
                    set_tag(&mut tags, state.id, tag);
                }
            } else {
                for state_id in block.state_ids {
                    set_tag(&mut tags, state_id, base_tag);
                }
            }
        }

        for &(block_type, species) in OVERWORLD_LEAVES {
            let block = required_block(block_type)?;
            let tag = TAG_CANOPY_BASE + species as u8;
            for state in Block::get_states_for_id(block.id) {
                let is_natural = state
                    .properties
                    .iter()
                    .any(|(key, value)| key == "persistent" && value == "false");
                if is_natural {
                    set_tag(&mut tags, state.id, tag);
                }
            }
        }

        for &(block_type, tag) in NETHER_CANOPIES {
            let block = required_block(block_type)?;
            for state_id in block.state_ids {
                set_tag(&mut tags, state_id, tag);
            }
        }

        Ok(Self {
            tags: tags.into_boxed_slice(),
            air_state_id,
            water_state_id,
        })
    }

    #[inline]
    fn classify(&self, state_id: u16) -> BlockClass {
        self.tags
            .get(usize::from(state_id))
            .copied()
            .map_or(BlockClass::Empty, BlockClass::from_tag)
    }
}

fn required_block(key: &str) -> PluginResult<Block> {
    Block::of(key).ok_or_else(|| format!("Missing vanilla block definition {key}"))
}

fn set_tag(tags: &mut [u8], state_id: u16, tag: u8) {
    if let Some(slot) = tags.get_mut(usize::from(state_id)) {
        *slot = tag;
    }
}

/// Precomputes the flat block-state classification table for Tree Feller.
pub(crate) fn initialize() -> PluginResult<()> {
    let table = TreeBlockTable::build()?;
    let _ = BLOCK_TABLE.set(table);
    Ok(())
}

pub(crate) fn clear() {
    CLAIMED_BLOCKS
        .lock()
        .expect("tree feller claimed blocks lock")
        .clear();
    VISITED_POOL
        .lock()
        .expect("tree feller visited pool lock")
        .clear();
}

pub(crate) fn activate_tree_feller(player: &Player) -> bool {
    let messages = i18n::for_player(player);
    player.show_actionbar(TextComponent::text(
        messages.text("ability.tree_feller.activated"),
    ));
    true
}

pub(crate) fn deactivate_tree_feller(player: &Player) {
    let messages = i18n::for_player(player);
    player.show_actionbar(TextComponent::text(
        messages.text("ability.tree_feller.expired"),
    ));
}

/// Matches unstripped natural tree trunk, wood, root, and nether stem block state IDs.
pub(crate) fn wood_kind_from_state_id(state_id: u16) -> Option<WoodKind> {
    let Some(table) = BLOCK_TABLE.get() else {
        tracing::error!("Tree Feller block table is not initialized");
        return None;
    };
    match table.classify(state_id) {
        BlockClass::Wood { kind, .. } => Some(kind),
        _ => None,
    }
}

/// Matches unstripped natural tree trunk, wood, root, and nether stem block IDs.
pub(crate) fn wood_kind_from_block_id(id: &str) -> Option<WoodKind> {
    match id {
        "oak_log" => Some(WoodKind::OakLog),
        "oak_wood" => Some(WoodKind::OakWood),
        "spruce_log" => Some(WoodKind::SpruceLog),
        "spruce_wood" => Some(WoodKind::SpruceWood),
        "birch_log" => Some(WoodKind::BirchLog),
        "birch_wood" => Some(WoodKind::BirchWood),
        "jungle_log" => Some(WoodKind::JungleLog),
        "jungle_wood" => Some(WoodKind::JungleWood),
        "acacia_log" => Some(WoodKind::AcaciaLog),
        "acacia_wood" => Some(WoodKind::AcaciaWood),
        "dark_oak_log" => Some(WoodKind::DarkOakLog),
        "dark_oak_wood" => Some(WoodKind::DarkOakWood),
        "cherry_log" => Some(WoodKind::CherryLog),
        "cherry_wood" => Some(WoodKind::CherryWood),
        "mangrove_log" => Some(WoodKind::MangroveLog),
        "mangrove_wood" => Some(WoodKind::MangroveWood),
        "mangrove_roots" => Some(WoodKind::MangroveRoots),
        "pale_oak_log" => Some(WoodKind::PaleOakLog),
        "pale_oak_wood" => Some(WoodKind::PaleOakWood),
        "crimson_stem" => Some(WoodKind::CrimsonStem),
        "crimson_hyphae" => Some(WoodKind::CrimsonHyphae),
        "warped_stem" => Some(WoodKind::WarpedStem),
        "warped_hyphae" => Some(WoodKind::WarpedHyphae),
        _ => None,
    }
}

/// Fells the connected natural tree when the player breaks a log with an axe while Tree Feller is active.
pub(crate) async fn try_fell_tree(
    player: &Player,
    world: &World,
    origin_kind: WoodKind,
    origin: BlockPos,
    publish: impl FnMut(&[(WoodKind, u16)]),
) {
    if !active_ability_manager::is_active(player_uuid(player), AbilityId::TreeFeller) {
        return;
    }
    let Some(stack) = player.get_item_in_hand(Hand::Right) else {
        return;
    };
    if !is_axe(&stack.get_registry_key().await) {
        return;
    }
    fell_tree_verified(world, origin_kind, origin, publish).await;
}

// FIXME(pumpkin-upstream): Survival-mode Tree Feller invokes this from
// `BlockDropItemEvent`, which is unfinished upstream, so survival-mode felling does not
// take effect in-game yet (only the `!should_drop` path in `block_break_event.rs` runs).
/// Fells a tree after the caller has already verified Tree Feller is active and an axe is held.
pub(crate) async fn fell_tree_verified(
    world: &World,
    origin_kind: WoodKind,
    origin: BlockPos,
    publish: impl FnMut(&[(WoodKind, u16)]),
) {
    let Some(table) = BLOCK_TABLE.get() else {
        tracing::error!("Tree Feller block table is not initialized");
        return;
    };

    let min_y = world.get_min_y();
    let origin_pos = GridPos::from(origin);
    let mut chunks = ChunkCache::new(world);
    let Some(plan) = collect_tree_blocks(origin_pos, origin_kind, min_y, |pos| {
        chunks
            .get_state_id(pos)
            .map_or((0, BlockClass::Empty), |state_id| {
                (state_id, table.classify(state_id))
            })
    }) else {
        return;
    };
    drop(chunks);

    let flags = BlockFlags::NOTIFY_NEIGHBORS | BlockFlags::NOTIFY_LISTENERS;
    let world_id: Arc<str> = Arc::from(world.get_id());
    let mut pending_drops = PendingDropGuard::new(publish);
    for (batch_idx, batch) in plan.extra_blocks().chunks(FELL_BATCH_SIZE).enumerate() {
        let mut batch_claims = BatchClaimGuard::claim(&CLAIMED_BLOCKS, &world_id, batch);
        if batch_claims.claimed_indices.is_empty() {
            continue;
        }
        let mut futures: Vec<Pin<Box<dyn Future<Output = WoodKind> + '_>>> =
            Vec::with_capacity(batch_claims.claimed_indices.len());
        for &slot in &batch_claims.claimed_indices {
            let block = &batch[slot];
            let pos = block.pos.to_block_pos();
            // Batch 0 runs immediately after BFS with no `.await` yet; later batches revalidate state.
            if batch_idx > 0 && world.get_block_state_id(pos) != block.state_id {
                continue;
            }
            let replacement = if block.waterlogged {
                table.water_state_id
            } else {
                table.air_state_id
            };
            let kind = block.kind;
            futures.push(Box::pin(async move {
                world.set_block_state(pos, replacement, flags).await;
                kind
            }));
        }
        if !futures.is_empty() {
            run_concurrent_batch(futures, |kind| pending_drops.record_removed(kind)).await;
        }
        batch_claims.release();
    }
}

/// Polls a bounded batch of futures concurrently, invoking `on_complete` as each resolves.
async fn run_concurrent_batch<T>(
    mut futures: Vec<Pin<Box<dyn Future<Output = T> + '_>>>,
    mut on_complete: impl FnMut(T),
) {
    poll_fn(|cx| {
        let mut index = 0;
        while index < futures.len() {
            match futures[index].as_mut().poll(cx) {
                Poll::Ready(value) => {
                    drop(futures.swap_remove(index));
                    on_complete(value);
                }
                Poll::Pending => {
                    index += 1;
                }
            }
        }
        if futures.is_empty() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
}

// FIXME(pumpkin-upstream): Only used by `BlockDropItemEvent` to attach felled log drops;
// cannot take effect until upstream finishes `BlockDropItemEvent`.
/// Appends merged stacked log items to a block drop list.
pub(crate) fn append_drops(items: &mut Vec<ItemStack>, drops: &[(WoodKind, u16)]) {
    for &(kind, total) in drops {
        let key = kind.item_key();
        for stack_count in split_stack_counts(total, LOG_MAX_STACK_SIZE) {
            items.push(ItemStack::new(key, stack_count));
        }
    }
}

fn split_stack_counts(mut total: u16, max_stack: u16) -> impl Iterator<Item = u8> {
    let limit = max_stack.clamp(1, u16::from(u8::MAX));
    std::iter::from_fn(move || {
        if total == 0 {
            return None;
        }
        let count = total.min(limit);
        total -= count;
        Some(count as u8)
    })
}

struct ChunkCache<'a> {
    world: &'a World,
    entries: Vec<(i32, i32, Option<Chunk>)>,
}

impl<'a> ChunkCache<'a> {
    fn new(world: &'a World) -> Self {
        Self {
            world,
            entries: Vec::with_capacity(CHUNK_CACHE_CAPACITY),
        }
    }

    #[inline]
    fn get_state_id(&mut self, pos: GridPos) -> Option<u16> {
        let cx = pos.x >> 4;
        let cz = pos.z >> 4;
        let local = BlockPos {
            x: pos.x & 15,
            y: pos.y,
            z: pos.z & 15,
        };
        for index in 0..self.entries.len() {
            let (cached_x, cached_z, _) = &self.entries[index];
            if *cached_x == cx && *cached_z == cz {
                if index > 0 {
                    self.entries.swap(0, index);
                }
                return self.entries[0]
                    .2
                    .as_ref()
                    .map(|chunk| chunk.get_block_state_id(local));
            }
        }
        let chunk = self.world.get_chunk(cx, cz);
        let state_id = chunk.as_ref().map(|chunk| chunk.get_block_state_id(local));
        self.entries.push((cx, cz, chunk));
        let last = self.entries.len() - 1;
        if last > 0 {
            self.entries.swap(0, last);
        }
        state_id
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct GridPos {
    x: i32,
    y: i32,
    z: i32,
}

impl GridPos {
    const fn to_block_pos(self) -> BlockPos {
        BlockPos {
            x: self.x,
            y: self.y,
            z: self.z,
        }
    }
}

impl From<BlockPos> for GridPos {
    fn from(pos: BlockPos) -> Self {
        Self {
            x: pos.x,
            y: pos.y,
            z: pos.z,
        }
    }
}

struct VisitedGrid {
    words: Vec<u64>,
    dirty_words: Vec<u16>,
}

impl VisitedGrid {
    fn new() -> Self {
        Self {
            words: vec![0; VISITED_WORDS],
            dirty_words: Vec::with_capacity(64),
        }
    }

    fn checkout() -> PooledVisitedGrid {
        let grid = VISITED_POOL
            .lock()
            .expect("tree feller visited pool lock")
            .pop()
            .unwrap_or_else(Self::new);
        PooledVisitedGrid { grid: Some(grid) }
    }

    fn reset(&mut self) {
        for index in self.dirty_words.drain(..) {
            self.words[usize::from(index)] = 0;
        }
    }

    /// Marks `(dx, dy, dz)` as visited if in bounds and previously unvisited.
    #[inline]
    fn visit(&mut self, dx: i32, dy: i32, dz: i32) -> bool {
        if !(-MAX_HORIZONTAL_RADIUS..=MAX_HORIZONTAL_RADIUS).contains(&dx)
            || !(-MAX_HORIZONTAL_RADIUS..=MAX_HORIZONTAL_RADIUS).contains(&dz)
            || !(MIN_DY..=MAX_DY).contains(&dy)
        {
            return false;
        }
        let x = (dx + MAX_HORIZONTAL_RADIUS) as usize;
        let z = (dz + MAX_HORIZONTAL_RADIUS) as usize;
        let y = (dy - MIN_DY) as usize;
        let bit = (y * HORIZONTAL_SPAN + z) * HORIZONTAL_SPAN + x;
        let word_idx = bit >> 6;
        let word = &mut self.words[word_idx];
        let mask = 1u64 << (bit & 63);
        if (*word & mask) != 0 {
            return false;
        }
        if *word == 0 {
            self.dirty_words.push(word_idx as u16);
        }
        *word |= mask;
        true
    }
}

struct PooledVisitedGrid {
    grid: Option<VisitedGrid>,
}

impl PooledVisitedGrid {
    #[inline]
    fn visit(&mut self, dx: i32, dy: i32, dz: i32) -> bool {
        self.grid.as_mut().is_some_and(|g| g.visit(dx, dy, dz))
    }
}

impl Drop for PooledVisitedGrid {
    fn drop(&mut self) {
        if let Some(mut grid) = self.grid.take() {
            grid.reset();
            let mut pool = VISITED_POOL.lock().expect("tree feller visited pool lock");
            if pool.len() < VISITED_POOL_MAX {
                pool.push(grid);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FelledBlock {
    pos: GridPos,
    state_id: u16,
    kind: WoodKind,
    waterlogged: bool,
}

#[derive(Debug, Eq, PartialEq)]
struct TreeFellPlan {
    blocks: Vec<FelledBlock>,
}

impl TreeFellPlan {
    fn extra_blocks(&self) -> &[FelledBlock] {
        &self.blocks[1..]
    }

    #[cfg(test)]
    fn collect_drops(&self) -> Vec<(WoodKind, u16)> {
        let mut counts = [0u16; WOOD_KIND_COUNT];
        for block in self.extra_blocks() {
            counts[block.kind as usize] = counts[block.kind as usize].saturating_add(1);
        }
        counts_to_drops(&counts)
    }
}

fn counts_to_drops(counts: &[u16; WOOD_KIND_COUNT]) -> Vec<(WoodKind, u16)> {
    let mut drops = Vec::new();
    for (index, &count) in counts.iter().enumerate() {
        if count > 0
            && let Some(kind) = WoodKind::from_index(index as u8)
        {
            drops.push((kind, count));
        }
    }
    drops
}

fn collect_tree_blocks(
    origin: GridPos,
    origin_kind: WoodKind,
    min_y: i32,
    mut sample_at: impl FnMut(GridPos) -> (u16, BlockClass),
) -> Option<TreeFellPlan> {
    let species = origin_kind.species();
    let mut visited = VisitedGrid::checkout();
    visited.visit(0, 0, 0);

    let mut queue = Vec::with_capacity(MAX_FELL_BLOCKS);
    queue.push(FelledBlock {
        pos: origin,
        state_id: 0,
        kind: origin_kind,
        waterlogged: false,
    });

    let mut has_canopy = false;
    let mut head = 0;
    while head < queue.len() {
        if queue.len() >= MAX_FELL_BLOCKS && has_canopy {
            break;
        }
        let current = queue[head].pos;
        head += 1;

        for dy in -1..=1 {
            let Some(ny) = current.y.checked_add(dy) else {
                continue;
            };
            if ny < min_y {
                continue;
            }
            let Some(ry) = ny.checked_sub(origin.y) else {
                continue;
            };
            for dz in -1..=1 {
                let Some(nz) = current.z.checked_add(dz) else {
                    continue;
                };
                let Some(rz) = nz.checked_sub(origin.z) else {
                    continue;
                };
                for dx in -1..=1 {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    let Some(nx) = current.x.checked_add(dx) else {
                        continue;
                    };
                    let Some(rx) = nx.checked_sub(origin.x) else {
                        continue;
                    };
                    if !visited.visit(rx, ry, rz) {
                        continue;
                    }
                    let neighbor = GridPos {
                        x: nx,
                        y: ny,
                        z: nz,
                    };
                    let (state_id, class) = sample_at(neighbor);
                    match class {
                        BlockClass::Wood { kind, waterlogged }
                            if kind.species() == species && queue.len() < MAX_FELL_BLOCKS =>
                        {
                            queue.push(FelledBlock {
                                pos: neighbor,
                                state_id,
                                kind,
                                waterlogged,
                            });
                        }
                        BlockClass::Canopy(canopy_species) if canopy_species == species => {
                            has_canopy = true;
                        }
                        BlockClass::Shroomlight
                            if matches!(species, TreeSpecies::Crimson | TreeSpecies::Warped) =>
                        {
                            has_canopy = true;
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    if !has_canopy || queue.len() <= 1 {
        return None;
    }
    Some(TreeFellPlan { blocks: queue })
}

struct BatchClaimGuard<'a> {
    claims: &'a Mutex<ClaimedBlockSet>,
    world_id: Arc<str>,
    positions: Vec<GridPos>,
    claimed_indices: Vec<usize>,
}

impl<'a> BatchClaimGuard<'a> {
    fn claim(
        claims: &'a Mutex<ClaimedBlockSet>,
        world_id: &Arc<str>,
        batch: &[FelledBlock],
    ) -> Self {
        let mut positions = Vec::with_capacity(batch.len());
        let mut claimed_indices = Vec::with_capacity(batch.len());
        let mut set = claims.lock().expect("tree feller claimed blocks lock");
        for (index, block) in batch.iter().enumerate() {
            if set.insert((Arc::clone(world_id), block.pos)) {
                positions.push(block.pos);
                claimed_indices.push(index);
            }
        }
        drop(set);
        Self {
            claims,
            world_id: Arc::clone(world_id),
            positions,
            claimed_indices,
        }
    }

    fn release(&mut self) {
        if self.positions.is_empty() {
            return;
        }
        let mut set = self.claims.lock().expect("tree feller claimed blocks lock");
        for pos in self.positions.drain(..) {
            set.remove(&(Arc::clone(&self.world_id), pos));
        }
    }
}

impl Drop for BatchClaimGuard<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
struct BlockClaimGuard<'a> {
    claims: &'a Mutex<ClaimedBlockSet>,
    key: ClaimedBlockKey,
}

#[cfg(test)]
impl<'a> BlockClaimGuard<'a> {
    fn try_claim(
        claims: &'a Mutex<ClaimedBlockSet>,
        world_id: Arc<str>,
        pos: GridPos,
    ) -> Option<Self> {
        let key = (world_id, pos);
        if claims
            .lock()
            .expect("tree feller claimed blocks lock")
            .insert(key.clone())
        {
            Some(Self { claims, key })
        } else {
            None
        }
    }
}

#[cfg(test)]
impl Drop for BlockClaimGuard<'_> {
    fn drop(&mut self) {
        self.claims
            .lock()
            .expect("tree feller claimed blocks lock")
            .remove(&self.key);
    }
}

/// Publishes completed removals to this event even if the felling loop is interrupted.
struct PendingDropGuard<F: FnMut(&[(WoodKind, u16)])> {
    publish: F,
    removed_counts: [u16; WOOD_KIND_COUNT],
}

impl<F: FnMut(&[(WoodKind, u16)])> PendingDropGuard<F> {
    fn new(publish: F) -> Self {
        Self {
            publish,
            removed_counts: [0; WOOD_KIND_COUNT],
        }
    }

    fn record_removed(&mut self, kind: WoodKind) {
        self.removed_counts[kind as usize] += 1;
    }
}

impl<F: FnMut(&[(WoodKind, u16)])> Drop for PendingDropGuard<F> {
    fn drop(&mut self) {
        let drops = counts_to_drops(&self.removed_counts);
        if !drops.is_empty() {
            (self.publish)(&drops);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn pos(x: i32, y: i32, z: i32) -> GridPos {
        GridPos { x, y, z }
    }

    #[test]
    fn recognizes_only_unstripped_natural_wood_blocks() {
        for (id, expected) in [
            ("oak_log", WoodKind::OakLog),
            ("oak_wood", WoodKind::OakWood),
            ("spruce_log", WoodKind::SpruceLog),
            ("birch_log", WoodKind::BirchLog),
            ("jungle_log", WoodKind::JungleLog),
            ("acacia_log", WoodKind::AcaciaLog),
            ("dark_oak_log", WoodKind::DarkOakLog),
            ("cherry_log", WoodKind::CherryLog),
            ("mangrove_log", WoodKind::MangroveLog),
            ("mangrove_wood", WoodKind::MangroveWood),
            ("mangrove_roots", WoodKind::MangroveRoots),
            ("pale_oak_log", WoodKind::PaleOakLog),
            ("crimson_stem", WoodKind::CrimsonStem),
            ("crimson_hyphae", WoodKind::CrimsonHyphae),
            ("warped_stem", WoodKind::WarpedStem),
            ("warped_hyphae", WoodKind::WarpedHyphae),
        ] {
            assert_eq!(wood_kind_from_block_id(id), Some(expected), "{id}");
        }

        for rejected in [
            "stripped_oak_log",
            "stripped_oak_wood",
            "stripped_crimson_stem",
            "stripped_warped_hyphae",
            "oak_planks",
            "oak_leaves",
            "mushroom_stem",
            "shroomlight",
            "stone",
        ] {
            assert_eq!(wood_kind_from_block_id(rejected), None, "{rejected}");
        }
    }

    #[test]
    fn round_trips_all_compact_block_tags() {
        assert_eq!(BlockClass::from_tag(TAG_EMPTY), BlockClass::Empty);
        assert_eq!(
            BlockClass::from_tag(TAG_CANOPY_SHROOMLIGHT),
            BlockClass::Shroomlight
        );

        for kind in WoodKind::ALL {
            let dry = TAG_WOOD_BASE + kind as u8;
            let wet = dry | TAG_WATERLOGGED_FLAG;
            assert_eq!(
                BlockClass::from_tag(dry),
                BlockClass::Wood {
                    kind,
                    waterlogged: false
                }
            );
            assert_eq!(
                BlockClass::from_tag(wet),
                BlockClass::Wood {
                    kind,
                    waterlogged: true
                }
            );
        }

        for species in TreeSpecies::ALL {
            let tag = TAG_CANOPY_BASE + species as u8;
            assert_eq!(BlockClass::from_tag(tag), BlockClass::Canopy(species));
        }
    }

    #[test]
    fn fells_diagonal_branches_with_natural_leaves_and_excludes_origin() {
        let mut world = HashMap::new();
        for p in [
            pos(0, 64, 0),
            pos(0, 65, 0),
            pos(1, 66, 1),
            pos(2, 67, 1),
            pos(0, 63, 0),
        ] {
            world.insert(
                p,
                BlockClass::Wood {
                    kind: WoodKind::AcaciaLog,
                    waterlogged: false,
                },
            );
        }
        world.insert(pos(2, 68, 1), BlockClass::Canopy(TreeSpecies::Acacia));

        let plan = collect_tree_blocks(pos(0, 64, 0), WoodKind::AcaciaLog, -64, |p| {
            let class = world.get(&p).copied().unwrap_or(BlockClass::Empty);
            let state_id = u16::try_from(p.y).unwrap_or(0);
            (state_id, class)
        })
        .unwrap();

        assert_eq!(plan.extra_blocks().len(), 4);
        assert!(plan.extra_blocks().iter().all(|b| b.pos != pos(0, 64, 0)));
        assert!(
            plan.extra_blocks()
                .iter()
                .all(|b| b.state_id == b.pos.y as u16)
        );
        assert_eq!(plan.collect_drops(), vec![(WoodKind::AcaciaLog, 4)]);
    }

    #[test]
    fn refuses_structures_without_matching_natural_canopy() {
        let mut world = HashMap::new();
        for y in 64..69 {
            world.insert(
                pos(0, y, 0),
                BlockClass::Wood {
                    kind: WoodKind::OakLog,
                    waterlogged: false,
                },
            );
        }
        // Wrong species leaves must not validate an oak structure.
        world.insert(pos(0, 69, 0), BlockClass::Canopy(TreeSpecies::Birch));

        let plan = collect_tree_blocks(pos(0, 64, 0), WoodKind::OakLog, -64, |p| {
            (1, world.get(&p).copied().unwrap_or(BlockClass::Empty))
        });
        assert_eq!(plan, None);
    }

    #[test]
    fn isolates_touching_trees_of_different_species() {
        let mut world = HashMap::new();
        for y in 64..67 {
            world.insert(
                pos(0, y, 0),
                BlockClass::Wood {
                    kind: WoodKind::OakLog,
                    waterlogged: false,
                },
            );
            world.insert(
                pos(1, y, 0),
                BlockClass::Wood {
                    kind: WoodKind::BirchLog,
                    waterlogged: false,
                },
            );
        }
        world.insert(pos(0, 67, 0), BlockClass::Canopy(TreeSpecies::Oak));
        world.insert(pos(1, 67, 0), BlockClass::Canopy(TreeSpecies::Birch));

        let plan = collect_tree_blocks(pos(0, 64, 0), WoodKind::OakLog, -64, |p| {
            (1, world.get(&p).copied().unwrap_or(BlockClass::Empty))
        })
        .unwrap();

        assert_eq!(plan.extra_blocks().len(), 2);
        assert!(plan.extra_blocks().iter().all(|b| b.pos.x == 0));
    }

    #[test]
    fn supports_mangrove_roots_waterlogged_and_nether_shroomlight() {
        let mut mangrove = HashMap::new();
        mangrove.insert(
            pos(0, 64, 0),
            BlockClass::Wood {
                kind: WoodKind::MangroveLog,
                waterlogged: false,
            },
        );
        mangrove.insert(
            pos(0, 65, 0),
            BlockClass::Wood {
                kind: WoodKind::MangroveWood,
                waterlogged: false,
            },
        );
        mangrove.insert(
            pos(0, 63, 1),
            BlockClass::Wood {
                kind: WoodKind::MangroveRoots,
                waterlogged: true,
            },
        );
        mangrove.insert(pos(0, 66, 0), BlockClass::Canopy(TreeSpecies::Mangrove));

        let plan = collect_tree_blocks(pos(0, 64, 0), WoodKind::MangroveLog, -64, |p| {
            (1, mangrove.get(&p).copied().unwrap_or(BlockClass::Empty))
        })
        .unwrap();

        assert_eq!(plan.extra_blocks().len(), 2);
        assert!(plan.extra_blocks().iter().any(|b| {
            b.pos == pos(0, 63, 1) && b.kind == WoodKind::MangroveRoots && b.waterlogged
        }));
        assert_eq!(
            plan.collect_drops(),
            vec![(WoodKind::MangroveWood, 1), (WoodKind::MangroveRoots, 1)]
        );

        let mut nether = HashMap::new();
        nether.insert(
            pos(0, 40, 0),
            BlockClass::Wood {
                kind: WoodKind::CrimsonStem,
                waterlogged: false,
            },
        );
        nether.insert(
            pos(0, 41, 0),
            BlockClass::Wood {
                kind: WoodKind::CrimsonHyphae,
                waterlogged: false,
            },
        );
        nether.insert(pos(0, 42, 0), BlockClass::Shroomlight);

        let nether_plan = collect_tree_blocks(pos(0, 40, 0), WoodKind::CrimsonStem, 0, |p| {
            (1, nether.get(&p).copied().unwrap_or(BlockClass::Empty))
        })
        .unwrap();
        assert_eq!(
            nether_plan.collect_drops(),
            vec![(WoodKind::CrimsonHyphae, 1)]
        );
    }

    #[test]
    fn enforces_block_cap_radius_bounds_and_queries_each_pos_once() {
        let mut world = HashMap::new();
        // Horizontal line extending past MAX_HORIZONTAL_RADIUS.
        for x in 0..=MAX_HORIZONTAL_RADIUS + 4 {
            world.insert(
                pos(x, 64, 0),
                BlockClass::Wood {
                    kind: WoodKind::OakLog,
                    waterlogged: false,
                },
            );
        }
        world.insert(pos(0, 65, 0), BlockClass::Canopy(TreeSpecies::Oak));

        let mut query_counts: HashMap<GridPos, usize> = HashMap::new();
        let plan = collect_tree_blocks(pos(0, 64, 0), WoodKind::OakLog, -64, |p| {
            *query_counts.entry(p).or_insert(0) += 1;
            (1, world.get(&p).copied().unwrap_or(BlockClass::Empty))
        })
        .unwrap();

        assert_eq!(plan.extra_blocks().len(), MAX_HORIZONTAL_RADIUS as usize);
        assert!(
            plan.extra_blocks()
                .iter()
                .all(|b| b.pos.x <= MAX_HORIZONTAL_RADIUS)
        );
        assert!(query_counts.values().all(|&count| count == 1));

        // Giant solid 2x2x80 trunk (320 logs > MAX_FELL_BLOCKS) with canopy at the top of the capped region.
        let mut giant = HashMap::new();
        for y in 0..80 {
            for x in 0..2 {
                for z in 0..2 {
                    giant.insert(
                        pos(x, y, z),
                        BlockClass::Wood {
                            kind: WoodKind::SpruceLog,
                            waterlogged: false,
                        },
                    );
                }
            }
        }
        giant.insert(pos(2, 63, 0), BlockClass::Canopy(TreeSpecies::Spruce));

        let capped = collect_tree_blocks(pos(0, 0, 0), WoodKind::SpruceLog, -64, |p| {
            (1, giant.get(&p).copied().unwrap_or(BlockClass::Empty))
        })
        .unwrap();
        assert_eq!(capped.blocks.len(), MAX_FELL_BLOCKS);
        assert_eq!(capped.extra_blocks().len(), MAX_FELL_BLOCKS - 1);
    }

    #[test]
    fn splits_drop_stacks() {
        assert_eq!(
            split_stack_counts(0, 64).collect::<Vec<_>>(),
            Vec::<u8>::new()
        );
        assert_eq!(split_stack_counts(64, 64).collect::<Vec<_>>(), vec![64]);
        assert_eq!(
            split_stack_counts(130, 64).collect::<Vec<_>>(),
            vec![64, 64, 2]
        );
    }

    #[test]
    fn block_claim_guard_rejects_duplicates_until_released() {
        let claims = Mutex::new(FxHashSet::default());
        let world: Arc<str> = Arc::from("overworld");
        let target = pos(4, 65, -2);

        {
            let first = BlockClaimGuard::try_claim(&claims, Arc::clone(&world), target);
            assert!(first.is_some());
            assert!(BlockClaimGuard::try_claim(&claims, Arc::clone(&world), target).is_none());
            assert!(BlockClaimGuard::try_claim(&claims, Arc::from("the_nether"), target).is_some());
        }

        assert!(BlockClaimGuard::try_claim(&claims, world, target).is_some());
    }

    #[test]
    fn pending_drop_guard_publishes_only_its_own_completed_removals() {
        let mut first_drops = Vec::new();
        let mut second_drops = Vec::new();
        {
            let mut first = PendingDropGuard::new(|drops| first_drops.extend_from_slice(drops));
            first.record_removed(WoodKind::OakLog);
            {
                let mut second =
                    PendingDropGuard::new(|drops| second_drops.extend_from_slice(drops));
                second.record_removed(WoodKind::BirchLog);
            }
            assert_eq!(second_drops, [(WoodKind::BirchLog, 1)]);
            first.record_removed(WoodKind::OakLog);
            first.record_removed(WoodKind::OakWood);
        }
        assert_eq!(first_drops, [(WoodKind::OakLog, 2), (WoodKind::OakWood, 1)]);
    }

    #[test]
    fn concurrent_batch_resolves_out_of_order_and_handles_early_drop() {
        use std::cell::RefCell;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::task::{Context, Waker};

        struct CountdownFuture {
            remaining_polls: usize,
            value: WoodKind,
            drops: Arc<AtomicUsize>,
        }

        impl Future for CountdownFuture {
            type Output = WoodKind;

            fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
                if self.remaining_polls == 0 {
                    Poll::Ready(self.value)
                } else {
                    self.remaining_polls -= 1;
                    Poll::Pending
                }
            }
        }

        impl Drop for CountdownFuture {
            fn drop(&mut self) {
                self.drops.fetch_add(1, Ordering::Relaxed);
            }
        }

        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);

        let empty_completed = RefCell::new(Vec::new());
        let mut empty_batch = Box::pin(run_concurrent_batch(
            Vec::<Pin<Box<dyn Future<Output = WoodKind>>>>::new(),
            |kind| empty_completed.borrow_mut().push(kind),
        ));
        assert!(empty_batch.as_mut().poll(&mut cx).is_ready());
        assert!(empty_completed.borrow().is_empty());

        let drops = Arc::new(AtomicUsize::new(0));
        let completed = RefCell::new(Vec::new());
        let futures: Vec<Pin<Box<dyn Future<Output = WoodKind>>>> = vec![
            Box::pin(CountdownFuture {
                remaining_polls: 2,
                value: WoodKind::OakLog,
                drops: Arc::clone(&drops),
            }),
            Box::pin(CountdownFuture {
                remaining_polls: 0,
                value: WoodKind::BirchLog,
                drops: Arc::clone(&drops),
            }),
            Box::pin(CountdownFuture {
                remaining_polls: 1,
                value: WoodKind::SpruceLog,
                drops: Arc::clone(&drops),
            }),
        ];
        {
            let mut batch = Box::pin(run_concurrent_batch(futures, |kind| {
                completed.borrow_mut().push(kind);
            }));
            assert!(batch.as_mut().poll(&mut cx).is_pending());
            assert_eq!(*completed.borrow(), [WoodKind::BirchLog]);
            assert_eq!(drops.load(Ordering::Relaxed), 1);

            assert!(batch.as_mut().poll(&mut cx).is_pending());
            assert_eq!(
                *completed.borrow(),
                [WoodKind::BirchLog, WoodKind::SpruceLog]
            );
            assert_eq!(drops.load(Ordering::Relaxed), 2);

            assert!(batch.as_mut().poll(&mut cx).is_ready());
            assert_eq!(
                *completed.borrow(),
                [WoodKind::BirchLog, WoodKind::SpruceLog, WoodKind::OakLog]
            );
            assert_eq!(drops.load(Ordering::Relaxed), 3);
        }

        let cancel_drops = Arc::new(AtomicUsize::new(0));
        let partial = RefCell::new(Vec::new());
        let cancel_futures: Vec<Pin<Box<dyn Future<Output = WoodKind>>>> = vec![
            Box::pin(CountdownFuture {
                remaining_polls: 0,
                value: WoodKind::CherryLog,
                drops: Arc::clone(&cancel_drops),
            }),
            Box::pin(CountdownFuture {
                remaining_polls: 3,
                value: WoodKind::AcaciaLog,
                drops: Arc::clone(&cancel_drops),
            }),
        ];
        {
            let mut batch = Box::pin(run_concurrent_batch(cancel_futures, |kind| {
                partial.borrow_mut().push(kind);
            }));
            assert!(batch.as_mut().poll(&mut cx).is_pending());
            assert_eq!(*partial.borrow(), [WoodKind::CherryLog]);
            assert_eq!(cancel_drops.load(Ordering::Relaxed), 1);
        }
        assert_eq!(*partial.borrow(), [WoodKind::CherryLog]);
        assert_eq!(cancel_drops.load(Ordering::Relaxed), 2);
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_tree_feller_bfs() {
        use std::hint::black_box;
        use std::time::Instant;

        // Build a synthetic oak tree with trunk + canopy.
        let mut world = std::collections::HashMap::new();
        for y in 64..70 {
            world.insert(
                (0, y, 0),
                (
                    2u16,
                    BlockClass::Wood {
                        kind: WoodKind::OakLog,
                        waterlogged: false,
                    },
                ),
            );
        }
        for dx in -2..=2 {
            for dz in -2..=2 {
                for y in 68..=71 {
                    world
                        .entry((dx, y, dz))
                        .or_insert((3u16, BlockClass::Canopy(TreeSpecies::Oak)));
                }
            }
        }

        let start = Instant::now();
        let mut count = 0usize;
        for _ in 0..2_000 {
            if let Some(plan) =
                collect_tree_blocks(GridPos { x: 0, y: 64, z: 0 }, WoodKind::OakLog, -64, |p| {
                    world
                        .get(&(p.x, p.y, p.z))
                        .copied()
                        .unwrap_or((0, BlockClass::Empty))
                })
            {
                count += plan.extra_blocks().len();
            }
        }
        black_box(count);
        println!("[BENCH] tree_feller_2000_bfs: {:?}", start.elapsed());
    }
}
