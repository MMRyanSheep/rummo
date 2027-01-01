//! Ambient spatial mana grid subsystem.
//!
//! Each world receives a deterministic 2D Simplex FBM baseline mana map keyed by chunk-aligned
//! cells. Depleted or cooling cells are stored sparsely in memory and recovered lazily in O(1)
//! using `std::time::Instant::now()`, avoiding per-tick scans and disk I/O.

pub(crate) mod config;
#[cfg(debug_assertions)]
pub(crate) mod debug_command;
mod field;
mod noise;

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use pumpkin_plugin_api::World;
use pumpkin_plugin_api::scheduler::{cancel_task, schedule_repeating_task};

use crate::fast_hash::FxHashMap;
use crate::skills::skill_manager::from_pumpkin_uuid;

#[allow(unused_imports)] // Public internal API surface for the upcoming magic skills branch.
pub(crate) use self::field::{CellManaSnapshot, ConsumeError, DrainOutcome, ManaPhase};

use self::field::{CellRef, ManaField};

/// Interval between background passes that evict naturally recovered zombie entries.
const CLEANUP_INTERVAL_TICKS: u64 = 20 * 60;

static CLEANUP_TASK: Mutex<Option<u32>> = Mutex::new(None);
static RUNTIME: LazyLock<Mutex<ManaRuntime>> =
    LazyLock::new(|| Mutex::new(ManaRuntime::new(config::ManaConfig::default())));

#[derive(Clone)]
struct WorldMeta {
    seed: u64,
    #[cfg(debug_assertions)]
    dimension: Box<str>,
    #[cfg(debug_assertions)]
    world_id: Box<str>,
}

struct ManaRuntime {
    field: ManaField,
    worlds: FxHashMap<u128, WorldMeta>,
}

impl ManaRuntime {
    fn new(config: config::ManaConfig) -> Self {
        Self {
            field: ManaField::new(config),
            worlds: FxHashMap::default(),
        }
    }

    fn clear(&mut self) {
        self.field.clear();
        self.worlds.clear();
    }
}

/// Snapshot of a `(2 * radius + 1)` square of cells around a center cell, used by debug tooling.
#[cfg(debug_assertions)]
pub(crate) struct ManaAreaSample {
    pub(crate) world_id: Box<str>,
    pub(crate) dimension: Box<str>,
    pub(crate) world_seed: u64,
    pub(crate) center_cx: i32,
    pub(crate) center_cz: i32,
    pub(crate) radius: i32,
    pub(crate) cells: Vec<CellManaSnapshot>,
    pub(crate) config: config::ManaConfig,
}

/// Snapshot + world metadata for a single cell, used by dev debug inspection commands.
#[cfg(debug_assertions)]
pub(crate) struct DebugCellInfo {
    pub(crate) world_id: Box<str>,
    pub(crate) dimension: Box<str>,
    pub(crate) snapshot: CellManaSnapshot,
    pub(crate) active_cells: usize,
    pub(crate) config: config::ManaConfig,
}

/// Initializes the in-memory mana grid from the loaded `mana.toml` configuration.
pub(crate) fn initialize(config: config::ManaConfig) {
    *RUNTIME.lock().expect("mana runtime lock") = ManaRuntime::new(config);
}

/// Cancels the background cleanup task and clears all in-memory mana state.
pub(crate) fn shutdown() {
    let previous = CLEANUP_TASK.lock().expect("mana cleanup lock").take();
    if let Some(task_id) = previous {
        cancel_task(task_id);
    }
    RUNTIME.lock().expect("mana runtime lock").clear();
}

/// Queries the mana state and regen multiplier of the cell containing `(block_x, block_z)`.
#[allow(dead_code)] // Public internal API surface for the upcoming magic skills branch.
pub(crate) fn query_at(world: &World, block_x: i32, block_z: i32) -> CellManaSnapshot {
    let (world_uuid, world_seed) = resolve_world_seed(world);
    let now = Instant::now();
    let runtime = RUNTIME.lock().expect("mana runtime lock");
    let cell = cell_ref(
        runtime.field.config(),
        world_uuid,
        world_seed,
        block_x,
        block_z,
    );
    runtime.field.query_cell(cell, now)
}

/// Drains up to `amount` mana from the cell at `(block_x, block_z)`, clamping at `0.0`.
///
/// Pass `cooldown = None` to use `default_cooldown_secs` from `mana.toml`.
#[allow(dead_code)] // Public internal API surface for the upcoming magic skills branch.
pub(crate) fn drain_at(
    world: &World,
    block_x: i32,
    block_z: i32,
    amount: f32,
    cooldown: Option<Duration>,
) -> DrainOutcome {
    let (world_uuid, world_seed) = resolve_world_seed(world);
    let now = Instant::now();
    let mut runtime = RUNTIME.lock().expect("mana runtime lock");
    let cell = cell_ref(
        runtime.field.config(),
        world_uuid,
        world_seed,
        block_x,
        block_z,
    );
    runtime.field.drain_cell(cell, amount, cooldown, now)
}

/// Strictly consumes `amount` mana from the cell at `(block_x, block_z)`.
///
/// Fails with [`ConsumeError`] without deducting mana or applying cooldown when balance is too low.
#[allow(dead_code)] // Public internal API surface for the upcoming magic skills branch.
pub(crate) fn try_consume_at(
    world: &World,
    block_x: i32,
    block_z: i32,
    amount: f32,
    cooldown: Option<Duration>,
) -> std::result::Result<CellManaSnapshot, ConsumeError> {
    let (world_uuid, world_seed) = resolve_world_seed(world);
    let now = Instant::now();
    let mut runtime = RUNTIME.lock().expect("mana runtime lock");
    let cell = cell_ref(
        runtime.field.config(),
        world_uuid,
        world_seed,
        block_x,
        block_z,
    );
    runtime.field.try_consume_cell(cell, amount, cooldown, now)
}

/// Resets the cell at `(block_x, block_z)` back to full baseline mana immediately.
#[allow(dead_code)] // Public internal API surface for the upcoming magic skills branch.
pub(crate) fn reset_at(world: &World, block_x: i32, block_z: i32) -> CellManaSnapshot {
    let (world_uuid, world_seed) = resolve_world_seed(world);
    let mut runtime = RUNTIME.lock().expect("mana runtime lock");
    let cell = cell_ref(
        runtime.field.config(),
        world_uuid,
        world_seed,
        block_x,
        block_z,
    );
    runtime.field.reset_cell(cell)
}

/// Returns how many non-full or cooling cells are currently tracked in memory.
#[allow(dead_code)] // Public internal API surface for diagnostics and future monitoring.
pub(crate) fn active_cell_count() -> usize {
    RUNTIME
        .lock()
        .expect("mana runtime lock")
        .field
        .active_cell_count()
}

/// Queries detailed cell + world diagnostics for dev debug commands in a single snapshot.
#[cfg(debug_assertions)]
pub(crate) fn debug_inspect_at(world: &World, block_x: i32, block_z: i32) -> DebugCellInfo {
    let (world_uuid, meta) = resolve_world_meta(world);
    let now = Instant::now();
    let runtime = RUNTIME.lock().expect("mana runtime lock");
    let config = *runtime.field.config();
    let cell = cell_ref(&config, world_uuid, meta.seed, block_x, block_z);
    let snapshot = runtime.field.query_cell(cell, now);
    DebugCellInfo {
        world_id: meta.world_id,
        dimension: meta.dimension,
        snapshot,
        active_cells: runtime.field.active_cell_count(),
        config,
    }
}

/// Samples a square grid of `(2 * radius + 1)^2` cells centered on `(block_x, block_z)` in row-major
/// order from north (`-Z`) to south (`+Z`) and west (`-X`) to east (`+X`).
#[cfg(debug_assertions)]
pub(crate) fn debug_sample_area(
    world: &World,
    block_x: i32,
    block_z: i32,
    radius: i32,
) -> ManaAreaSample {
    let (world_uuid, meta) = resolve_world_meta(world);
    let now = Instant::now();
    let runtime = RUNTIME.lock().expect("mana runtime lock");
    let config = *runtime.field.config();
    let center_cx = config.block_to_cell(block_x);
    let center_cz = config.block_to_cell(block_z);

    let diameter = (radius * 2 + 1).max(1) as usize;
    let mut cells = Vec::with_capacity(diameter * diameter);
    for dz in -radius..=radius {
        for dx in -radius..=radius {
            let cell = CellRef {
                world_uuid,
                world_seed: meta.seed,
                cx: center_cx.saturating_add(dx),
                cz: center_cz.saturating_add(dz),
            };
            cells.push(runtime.field.query_cell(cell, now));
        }
    }

    ManaAreaSample {
        world_id: meta.world_id,
        dimension: meta.dimension,
        world_seed: meta.seed,
        center_cx,
        center_cz,
        radius,
        cells,
        config,
    }
}

#[inline]
const fn cell_ref(
    config: &config::ManaConfig,
    world_uuid: u128,
    world_seed: u64,
    block_x: i32,
    block_z: i32,
) -> CellRef {
    CellRef {
        world_uuid,
        world_seed,
        cx: config.block_to_cell(block_x),
        cz: config.block_to_cell(block_z),
    }
}

/// Starts the repeating background task that evicts naturally recovered cell entries.
pub(crate) fn schedule_cleanup() {
    let task_id =
        schedule_repeating_task(CLEANUP_INTERVAL_TICKS, CLEANUP_INTERVAL_TICKS, |_| async {
            let now = Instant::now();
            let _ = RUNTIME
                .lock()
                .expect("mana runtime lock")
                .field
                .cleanup_recovered(now);
        });
    let previous = CLEANUP_TASK
        .lock()
        .expect("mana cleanup lock")
        .replace(task_id);
    if let Some(previous) = previous {
        cancel_task(previous);
    }
}

/// Resolves and caches a world's derived seed without holding any mutex across host WIT calls.
fn resolve_world_seed(world: &World) -> (u128, u64) {
    let world_uuid = from_pumpkin_uuid(world.get_uuid());
    if let Some(meta) = RUNTIME
        .lock()
        .expect("mana runtime lock")
        .worlds
        .get(&world_uuid)
    {
        return (world_uuid, meta.seed);
    }
    let meta = build_world_meta(world);
    let seed = meta.seed;
    RUNTIME
        .lock()
        .expect("mana runtime lock")
        .worlds
        .entry(world_uuid)
        .or_insert(meta);
    (world_uuid, seed)
}

#[cfg(debug_assertions)]
fn resolve_world_meta(world: &World) -> (u128, WorldMeta) {
    let world_uuid = from_pumpkin_uuid(world.get_uuid());
    if let Some(meta) = RUNTIME
        .lock()
        .expect("mana runtime lock")
        .worlds
        .get(&world_uuid)
        .cloned()
    {
        return (world_uuid, meta);
    }
    let meta = build_world_meta(world);
    let stored = RUNTIME
        .lock()
        .expect("mana runtime lock")
        .worlds
        .entry(world_uuid)
        .or_insert(meta)
        .clone();
    (world_uuid, stored)
}

fn build_world_meta(world: &World) -> WorldMeta {
    let raw_seed = world.get_seed();
    let dimension = world.get_dimension();
    let world_id = world.get_id();
    let seed = noise::derive_world_seed(raw_seed, &dimension, &world_id);
    WorldMeta {
        seed,
        #[cfg(debug_assertions)]
        dimension: dimension.into_boxed_str(),
        #[cfg(debug_assertions)]
        world_id: world_id.into_boxed_str(),
    }
}
