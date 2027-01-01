//! Sparse in-memory mana cell state machine with O(1) two-phase lazy recovery.

use std::time::{Duration, Instant};

use crate::fast_hash::FxHashMap;

use super::config::ManaConfig;
use super::noise;

/// Tolerance used when checking whether linear recovery has reached `base_mana`.
const FULL_EPSILON: f32 = 1e-4;
/// Upper bound on seconds converted to `Duration::from_secs_f32` to guarantee panic-freedom.
const MAX_ETA_SECS: f32 = 1.0e12;

/// Resolved cell coordinates paired with the owning world's identity and derived noise seed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CellRef {
    pub(crate) world_uuid: u128,
    pub(crate) world_seed: u64,
    pub(crate) cx: i32,
    pub(crate) cz: i32,
}

impl CellRef {
    #[inline]
    const fn key(self) -> CellKey {
        CellKey {
            world_uuid: self.world_uuid,
            cx: self.cx,
            cz: self.cz,
        }
    }
}

/// Unique map key identifying one mana grid cell in a specific world.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct CellKey {
    world_uuid: u128,
    cx: i32,
    cz: i32,
}

/// Sparse runtime anchor stored only for cells that are cooling down or below baseline mana.
#[derive(Clone, Copy, Debug)]
struct CellManaState {
    base_mana: f32,
    mana_at_anchor: f32,
    regen_start: Instant,
    regen_per_sec: f32,
}

struct EvaluatedCell {
    current_mana: f32,
    phase: ManaPhase,
    eta_to_full: Duration,
    is_full: bool,
}

impl CellManaState {
    /// Evaluates current mana, phase, and time to full at monotonic instant `now` in O(1).
    fn evaluate(&self, now: Instant) -> EvaluatedCell {
        if now < self.regen_start {
            let remaining = self.regen_start.saturating_duration_since(now);
            let current = self.mana_at_anchor.clamp(0.0, self.base_mana);
            let missing = (self.base_mana - current).max(0.0);
            let recovery = secs_to_duration(missing / self.regen_per_sec);
            return EvaluatedCell {
                current_mana: current,
                phase: ManaPhase::Cooldown { remaining },
                eta_to_full: remaining.saturating_add(recovery),
                is_full: false,
            };
        }

        let elapsed_secs = now
            .saturating_duration_since(self.regen_start)
            .as_secs_f32();
        let recovered = self.mana_at_anchor + self.regen_per_sec * elapsed_secs;
        if recovered >= self.base_mana - FULL_EPSILON {
            return EvaluatedCell {
                current_mana: self.base_mana,
                phase: ManaPhase::Full,
                eta_to_full: Duration::ZERO,
                is_full: true,
            };
        }

        let current = recovered.max(0.0);
        let missing = (self.base_mana - current).max(0.0);
        EvaluatedCell {
            current_mana: current,
            phase: ManaPhase::Recovering {
                rate_per_sec: self.regen_per_sec,
            },
            eta_to_full: secs_to_duration(missing / self.regen_per_sec),
            is_full: false,
        }
    }
}

/// Current recovery phase of a mana grid cell.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)] // Public internal API surface for the upcoming magic skills branch.
pub(crate) enum ManaPhase {
    /// At full baseline mana capacity.
    Full,
    /// Post-consumption stasis; mana does not recover until `remaining` reaches zero.
    Cooldown { remaining: Duration },
    /// Cooldown has finished; mana is recovering linearly at `rate_per_sec`.
    Recovering { rate_per_sec: f32 },
}

/// Point-in-time read view of a single mana grid cell.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)] // Public internal API surface for the upcoming magic skills branch.
pub(crate) struct CellManaSnapshot {
    pub(crate) cx: i32,
    pub(crate) cz: i32,
    pub(crate) world_seed: u64,
    pub(crate) current_mana: f32,
    pub(crate) base_mana: f32,
    pub(crate) regen_multiplier: f32,
    pub(crate) phase: ManaPhase,
    pub(crate) eta_to_full: Duration,
}

impl CellManaSnapshot {
    /// Returns `current_mana / base_mana` clamped to `0.0..=1.0`.
    #[cfg(any(debug_assertions, test))]
    #[inline]
    pub(crate) fn fill_ratio(&self) -> f32 {
        if self.base_mana <= 0.0 {
            return 0.0;
        }
        (self.current_mana / self.base_mana).clamp(0.0, 1.0)
    }
}

/// Result of a clamped drain operation (`drain_cell` / `drain_at`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)] // Public internal API surface for the upcoming magic skills branch.
pub(crate) struct DrainOutcome {
    pub(crate) drained: f32,
    pub(crate) snapshot: CellManaSnapshot,
}

/// Failure returned by strict consumption (`try_consume_cell` / `try_consume_at`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)] // Public internal API surface for the upcoming magic skills branch.
pub(crate) struct ConsumeError {
    pub(crate) available: f32,
    pub(crate) required: f32,
}

/// Pure in-memory sparse grid tracking active (non-full or cooling) mana cells.
pub(crate) struct ManaField {
    config: ManaConfig,
    cells: FxHashMap<CellKey, CellManaState>,
}

impl ManaField {
    pub(crate) fn new(config: ManaConfig) -> Self {
        Self {
            config,
            cells: FxHashMap::default(),
        }
    }

    #[inline]
    pub(crate) const fn config(&self) -> &ManaConfig {
        &self.config
    }

    #[inline]
    pub(crate) fn active_cell_count(&self) -> usize {
        self.cells.len()
    }

    pub(crate) fn clear(&mut self) {
        self.cells.clear();
    }

    /// Queries the current mana snapshot of `cell` without mutating internal state.
    pub(crate) fn query_cell(&self, cell: CellRef, now: Instant) -> CellManaSnapshot {
        if let Some(state) = self.cells.get(&cell.key()) {
            let evaluated = state.evaluate(now);
            return self.build_snapshot(cell, state.base_mana, evaluated);
        }

        let base_mana = noise::base_mana_for_cell(cell.world_seed, cell.cx, cell.cz, &self.config);
        self.full_snapshot(cell, base_mana)
    }

    /// Drains up to `amount` mana from `cell`, clamping at `0.0` and applying cooldown.
    ///
    /// Non-finite or `<= 0.0` amounts are treated as a no-op.
    pub(crate) fn drain_cell(
        &mut self,
        cell: CellRef,
        amount: f32,
        cooldown: Option<Duration>,
        now: Instant,
    ) -> DrainOutcome {
        if !amount.is_finite() || amount <= 0.0 {
            return DrainOutcome {
                drained: 0.0,
                snapshot: self.query_cell(cell, now),
            };
        }

        let (base_mana, current_mana, prev_regen_start) = self.resolve_for_mutation(cell, now);
        let drained = amount.min(current_mana);
        let remaining_mana = (current_mana - drained).max(0.0);
        let snapshot = self.commit_mutation(
            cell,
            base_mana,
            remaining_mana,
            prev_regen_start,
            cooldown,
            now,
        );
        DrainOutcome { drained, snapshot }
    }

    /// Strictly consumes `amount` mana from `cell`, failing without side effects if current mana
    /// is below `amount`.
    #[allow(dead_code)] // Public internal API surface for the upcoming magic skills branch.
    pub(crate) fn try_consume_cell(
        &mut self,
        cell: CellRef,
        amount: f32,
        cooldown: Option<Duration>,
        now: Instant,
    ) -> Result<CellManaSnapshot, ConsumeError> {
        if !amount.is_finite() || amount < 0.0 {
            let current = self.query_cell(cell, now);
            return Err(ConsumeError {
                available: current.current_mana,
                required: amount,
            });
        }
        if amount == 0.0 {
            return Ok(self.query_cell(cell, now));
        }

        let (base_mana, current_mana, prev_regen_start) = self.resolve_for_mutation(cell, now);
        if current_mana < amount {
            return Err(ConsumeError {
                available: current_mana,
                required: amount,
            });
        }

        let remaining_mana = (current_mana - amount).max(0.0);
        Ok(self.commit_mutation(
            cell,
            base_mana,
            remaining_mana,
            prev_regen_start,
            cooldown,
            now,
        ))
    }

    /// Immediately restores `cell` to full baseline mana and evicts any active entry.
    pub(crate) fn reset_cell(&mut self, cell: CellRef) -> CellManaSnapshot {
        let base_mana = self.cells.remove(&cell.key()).map_or_else(
            || noise::base_mana_for_cell(cell.world_seed, cell.cx, cell.cz, &self.config),
            |state| state.base_mana,
        );
        self.full_snapshot(cell, base_mana)
    }

    /// Evicts entries that have finished cooldown and recovered back to full baseline mana.
    pub(crate) fn cleanup_recovered(&mut self, now: Instant) -> usize {
        let before = self.cells.len();
        self.cells.retain(|_, state| !state.evaluate(now).is_full);
        before - self.cells.len()
    }

    fn resolve_for_mutation(&self, cell: CellRef, now: Instant) -> (f32, f32, Option<Instant>) {
        if let Some(state) = self.cells.get(&cell.key()) {
            let evaluated = state.evaluate(now);
            let active_regen_start = (!evaluated.is_full).then_some(state.regen_start);
            return (state.base_mana, evaluated.current_mana, active_regen_start);
        }
        let base_mana = noise::base_mana_for_cell(cell.world_seed, cell.cx, cell.cz, &self.config);
        (base_mana, base_mana, None)
    }

    fn commit_mutation(
        &mut self,
        cell: CellRef,
        base_mana: f32,
        remaining_mana: f32,
        prev_regen_start: Option<Instant>,
        cooldown: Option<Duration>,
        now: Instant,
    ) -> CellManaSnapshot {
        let cooldown = cooldown.unwrap_or_else(|| self.config.default_cooldown());
        let cast_regen_start = now.checked_add(cooldown).unwrap_or(now);
        // Never allow a shorter cast cooldown to truncate an already-active longer cooldown.
        let regen_start =
            prev_regen_start.map_or(cast_regen_start, |prev| prev.max(cast_regen_start));

        let next_state = CellManaState {
            base_mana,
            mana_at_anchor: remaining_mana,
            regen_start,
            regen_per_sec: self.config.default_regen_per_sec,
        };
        let evaluated = next_state.evaluate(now);

        let key = cell.key();
        if evaluated.is_full {
            self.cells.remove(&key);
        } else if let Some(slot) = self.cells.get_mut(&key) {
            *slot = next_state;
        } else {
            self.cells.insert(key, next_state);
        }

        self.build_snapshot(cell, base_mana, evaluated)
    }

    fn full_snapshot(&self, cell: CellRef, base_mana: f32) -> CellManaSnapshot {
        self.build_snapshot(
            cell,
            base_mana,
            EvaluatedCell {
                current_mana: base_mana,
                phase: ManaPhase::Full,
                eta_to_full: Duration::ZERO,
                is_full: true,
            },
        )
    }

    fn build_snapshot(
        &self,
        cell: CellRef,
        base_mana: f32,
        evaluated: EvaluatedCell,
    ) -> CellManaSnapshot {
        CellManaSnapshot {
            cx: cell.cx,
            cz: cell.cz,
            world_seed: cell.world_seed,
            current_mana: evaluated.current_mana,
            base_mana,
            regen_multiplier: self.config.regen_multiplier(evaluated.current_mana),
            phase: evaluated.phase,
            eta_to_full: evaluated.eta_to_full,
        }
    }
}

#[inline]
fn secs_to_duration(secs: f32) -> Duration {
    if !secs.is_finite() || secs <= 0.0 {
        return Duration::ZERO;
    }
    Duration::from_secs_f32(secs.min(MAX_ETA_SECS))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_field() -> ManaField {
        ManaField::new(ManaConfig::default())
    }

    fn cell(world_seed: u64, cx: i32, cz: i32) -> CellRef {
        CellRef {
            world_uuid: 1,
            world_seed,
            cx,
            cz,
        }
    }

    #[test]
    fn untouched_cell_reports_full_without_allocating_state() {
        let field = test_field();
        let now = Instant::now();
        let snap = field.query_cell(cell(99, 4, -7), now);

        assert_eq!(snap.phase, ManaPhase::Full);
        assert_eq!(snap.current_mana, snap.base_mana);
        assert_eq!(snap.eta_to_full, Duration::ZERO);
        assert!((snap.fill_ratio() - 1.0).abs() < 1e-6);
        assert_eq!(field.active_cell_count(), 0);
    }

    #[test]
    fn two_phase_lazy_recovery_and_cleanup() {
        let mut field = test_field();
        let t0 = Instant::now();
        let target = cell(1234, 0, 0);
        let initial = field.query_cell(target, t0);

        let drain = field.drain_cell(target, 60.0, Some(Duration::from_secs(10)), t0);
        assert!((drain.drained - 60.0).abs() < 1e-4);
        assert!((drain.snapshot.current_mana - (initial.base_mana - 60.0)).abs() < 1e-4);
        assert_eq!(
            drain.snapshot.phase,
            ManaPhase::Cooldown {
                remaining: Duration::from_secs(10),
            }
        );
        assert_eq!(drain.snapshot.eta_to_full, Duration::from_secs(70));
        assert_eq!(field.active_cell_count(), 1);

        // During cooldown, mana stays frozen.
        let mid_cd = field.query_cell(target, t0 + Duration::from_secs(6));
        assert!((mid_cd.current_mana - (initial.base_mana - 60.0)).abs() < 1e-4);
        assert_eq!(
            mid_cd.phase,
            ManaPhase::Cooldown {
                remaining: Duration::from_secs(4),
            }
        );

        // 25s after cooldown ends, linear recovery at 1.0/s restores 25 mana.
        let recovering = field.query_cell(target, t0 + Duration::from_secs(35));
        assert!((recovering.current_mana - (initial.base_mana - 35.0)).abs() < 1e-3);
        assert_eq!(
            recovering.phase,
            ManaPhase::Recovering { rate_per_sec: 1.0 }
        );
        assert_eq!(field.cleanup_recovered(t0 + Duration::from_secs(35)), 0);
        assert_eq!(field.active_cell_count(), 1);

        // After 70s total (10s cooldown + 60s linear regen), cell is full and cleaned up.
        let full = field.query_cell(target, t0 + Duration::from_secs(70));
        assert_eq!(full.phase, ManaPhase::Full);
        assert!((full.current_mana - initial.base_mana).abs() < 1e-4);
        assert_eq!(full.eta_to_full, Duration::ZERO);

        assert_eq!(field.cleanup_recovered(t0 + Duration::from_secs(70)), 1);
        assert_eq!(field.active_cell_count(), 0);
    }

    #[test]
    fn drain_clamps_to_zero_while_try_consume_is_strict() {
        let mut field = test_field();
        let t0 = Instant::now();
        let target = cell(777, 2, 3);
        let initial = field.query_cell(target, t0);

        // Strict consume fails without mutating cell or adding an active entry.
        let err = field
            .try_consume_cell(target, initial.base_mana + 50.0, None, t0)
            .unwrap_err();
        assert!((err.available - initial.base_mana).abs() < 1e-4);
        assert_eq!(field.active_cell_count(), 0);

        // Strict consume succeeds when balance is sufficient.
        let ok = field
            .try_consume_cell(target, 50.0, Some(Duration::from_secs(5)), t0)
            .unwrap();
        assert!((ok.current_mana - (initial.base_mana - 50.0)).abs() < 1e-4);

        // Drain clamps remaining mana to 0.0 and returns exact drained amount.
        let drain = field.drain_cell(target, 10_000.0, Some(Duration::from_secs(5)), t0);
        assert!((drain.drained - (initial.base_mana - 50.0)).abs() < 1e-3);
        assert_eq!(drain.snapshot.current_mana, 0.0);
        assert!((drain.snapshot.regen_multiplier - 1.0).abs() < 1e-6);
    }

    #[test]
    fn shorter_cooldown_never_overwrites_active_longer_cooldown() {
        let mut field = test_field();
        let t0 = Instant::now();
        let target = cell(55, 0, 0);

        let _ = field.drain_cell(target, 50.0, Some(Duration::from_secs(60)), t0);
        let second = field.drain_cell(
            target,
            10.0,
            Some(Duration::from_secs(5)),
            t0 + Duration::from_secs(2),
        );
        assert_eq!(
            second.snapshot.phase,
            ManaPhase::Cooldown {
                remaining: Duration::from_secs(58),
            }
        );
    }

    #[test]
    fn reset_restores_cell_immediately_and_ignores_invalid_amounts() {
        let mut field = test_field();
        let t0 = Instant::now();
        let target = cell(88, 1, 1);

        let noop = field.drain_cell(target, f32::NAN, None, t0);
        assert_eq!(noop.drained, 0.0);
        assert_eq!(field.active_cell_count(), 0);

        let _ = field.drain_cell(target, 80.0, Some(Duration::from_secs(20)), t0);
        assert_eq!(field.active_cell_count(), 1);

        let reset = field.reset_cell(target);
        assert_eq!(reset.phase, ManaPhase::Full);
        assert_eq!(reset.current_mana, reset.base_mana);
        assert_eq!(field.active_cell_count(), 0);
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_mana_grid() {
        use std::hint::black_box;

        let mut field = test_field();
        let t0 = Instant::now();

        let t_drain = Instant::now();
        for p in 0i32..300 {
            let target = cell(42, p % 30, p / 30);
            let outcome = field.drain_cell(target, 25.0, None, t0);
            black_box(outcome.snapshot.regen_multiplier);
        }
        let drain_elapsed = t_drain.elapsed();

        let t_query = Instant::now();
        let mut mult_acc = 0.0_f64;
        for i in 0i32..100_000 {
            let target = cell(42, i % 60, (i / 60) % 60);
            let snap = field.query_cell(target, t0 + Duration::from_secs(12));
            mult_acc += f64::from(snap.regen_multiplier);
        }
        black_box(mult_acc);
        let query_elapsed = t_query.elapsed();

        let t_cleanup = Instant::now();
        let removed = field.cleanup_recovered(t0 + Duration::from_secs(600));
        black_box(removed);
        let cleanup_elapsed = t_cleanup.elapsed();

        println!(
            "[BENCH] mana_grid_300ccu: 300_drain={drain_elapsed:?}, 100k_query={query_elapsed:?}, cleanup_300={cleanup_elapsed:?} (removed={removed})"
        );
    }
}
