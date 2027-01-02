//! Deterministic pure-Rust 2D Simplex + FBM noise used to compute each cell's baseline mana.

use std::f64::consts::FRAC_1_SQRT_2;

use super::config::ManaConfig;

// 2D Simplex skew and unskew constants: F2 = (sqrt(3) - 1) / 2, G2 = (3 - sqrt(3)) / 6.
const F2: f64 = 0.366_025_403_784_438_6;
const G2: f64 = 0.211_324_865_405_187_13;

// Calibrated scale for unit-length 2D gradients so simplex output fills [-1.0, 1.0] smoothly
// without collapsing values tightly around the midpoint.
const SIMPLEX_GAIN: f64 = 108.0;

// cos(22.5°) and sin(22.5°) for 16 evenly spaced unit vectors around the circle.
const COS_22_5: f64 = 0.923_879_532_511_286_7;
const SIN_22_5: f64 = 0.382_683_432_365_089_8;

// 16 evenly spaced unit vectors around the circle (every 22.5 degrees) for isotropic gradients.
const GRADIENTS_2D: [(f64, f64); 16] = [
    (1.0, 0.0),
    (COS_22_5, SIN_22_5),
    (FRAC_1_SQRT_2, FRAC_1_SQRT_2),
    (SIN_22_5, COS_22_5),
    (0.0, 1.0),
    (-SIN_22_5, COS_22_5),
    (-FRAC_1_SQRT_2, FRAC_1_SQRT_2),
    (-COS_22_5, SIN_22_5),
    (-1.0, 0.0),
    (-COS_22_5, -SIN_22_5),
    (-FRAC_1_SQRT_2, -FRAC_1_SQRT_2),
    (-SIN_22_5, -COS_22_5),
    (0.0, -1.0),
    (SIN_22_5, -COS_22_5),
    (FRAC_1_SQRT_2, -FRAC_1_SQRT_2),
    (COS_22_5, -SIN_22_5),
];

/// Derives a deterministic 64-bit mana field seed unique to each world/dimension.
pub(crate) fn derive_world_seed(world_seed: i64, dimension: &str, world_id: &str) -> u64 {
    let mut state = splitmix64(world_seed as u64 ^ 0x9e37_79b9_7f4a_7c15);
    state = mix_str(state, dimension);
    state = mix_str(state ^ 0xbf58_476d_1ce4_e5b9, world_id);
    splitmix64(state)
}

/// Computes the deterministic baseline mana capacity for cell `(cx, cz)` in `[min_base_mana, max_base_mana]`.
pub(crate) fn base_mana_for_cell(seed: u64, cx: i32, cz: i32, config: &ManaConfig) -> f32 {
    let world_x = config.cell_center(cx);
    let world_z = config.cell_center(cz);
    let normalized = sample_fbm_01(
        seed,
        world_x,
        world_z,
        config.wavelength,
        config.octaves,
        config.persistence,
        config.lacunarity,
    );
    config.min_base_mana + (config.max_base_mana - config.min_base_mana) * normalized
}

/// Samples normalized 2D FBM Simplex noise in `[0.0, 1.0]` at world coordinates `(x, z)`.
pub(crate) fn sample_fbm_01(
    seed: u64,
    x: f64,
    z: f64,
    wavelength: f64,
    octaves: u8,
    persistence: f64,
    lacunarity: f64,
) -> f32 {
    let base_x = x / wavelength;
    let base_z = z / wavelength;

    let mut total = 0.0_f64;
    let mut amplitude = 1.0_f64;
    let mut amplitude_sum = 0.0_f64;
    let mut frequency = 1.0_f64;

    for octave in 0..octaves {
        let octave_seed =
            splitmix64(seed.wrapping_add(u64::from(octave).wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        // Small per-octave origin offset prevents octaves from aligning at (0, 0).
        let offset_x = ((octave_seed & 0xffff) as f64) * (1.0 / 65_536.0) * 19.0;
        let offset_z = (((octave_seed >> 16) & 0xffff) as f64) * (1.0 / 65_536.0) * 19.0;
        let sample = simplex_2d(
            octave_seed,
            base_x * frequency + offset_x,
            base_z * frequency + offset_z,
        );
        total += sample * amplitude;
        amplitude_sum += amplitude;
        amplitude *= persistence;
        frequency *= lacunarity;
    }

    if amplitude_sum <= 0.0 {
        return 0.5;
    }
    let normalized = ((total / amplitude_sum) * 0.5 + 0.5).clamp(0.0, 1.0);
    normalized as f32
}

/// Evaluates one octave of 2D Simplex noise, returning a value in `[-1.0, 1.0]`.
fn simplex_2d(seed: u64, x: f64, y: f64) -> f64 {
    let skew = (x + y) * F2;
    let i = (x + skew).floor() as i64;
    let j = (y + skew).floor() as i64;

    let unskew = (i + j) as f64 * G2;
    let x0 = x - (i as f64 - unskew);
    let y0 = y - (j as f64 - unskew);

    // Lower triangle (0,0)->(1,0)->(1,1) when x0 > y0, upper triangle (0,0)->(0,1)->(1,1) otherwise.
    let (i1, j1) = if x0 > y0 {
        (1_i64, 0_i64)
    } else {
        (0_i64, 1_i64)
    };

    let x1 = x0 - i1 as f64 + G2;
    let y1 = y0 - j1 as f64 + G2;
    let x2 = x0 - 1.0 + 2.0 * G2;
    let y2 = y0 - 1.0 + 2.0 * G2;

    let n0 = corner_contribution(seed, i, j, x0, y0);
    let n1 = corner_contribution(seed, i.wrapping_add(i1), j.wrapping_add(j1), x1, y1);
    let n2 = corner_contribution(seed, i.wrapping_add(1), j.wrapping_add(1), x2, y2);

    (SIMPLEX_GAIN * (n0 + n1 + n2)).clamp(-1.0, 1.0)
}

#[inline]
fn corner_contribution(seed: u64, lattice_x: i64, lattice_y: i64, dx: f64, dy: f64) -> f64 {
    let t = 0.5 - dx * dx - dy * dy;
    if t <= 0.0 {
        return 0.0;
    }
    let t2 = t * t;
    let hash = hash_lattice(seed, lattice_x, lattice_y);
    let (gx, gy) = GRADIENTS_2D[(hash & 15) as usize];
    (t2 * t2) * (gx * dx + gy * dy)
}

#[inline]
fn hash_lattice(seed: u64, x: i64, y: i64) -> u64 {
    let h = seed
        ^ (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (y as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    splitmix64(h)
}

#[inline]
fn mix_str(mut state: u64, text: &str) -> u64 {
    for &byte in text.as_bytes() {
        state ^= u64::from(byte);
        state = state.wrapping_mul(0x0000_0100_0000_01b3);
    }
    state
}

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_for_same_seed_and_coordinates() {
        let config = ManaConfig::default();
        let seed = derive_world_seed(12_345, "minecraft:overworld", "world");
        for cx in -5..=5 {
            for cz in -5..=5 {
                let first = base_mana_for_cell(seed, cx, cz, &config);
                let second = base_mana_for_cell(seed, cx, cz, &config);
                assert_eq!(first, second);
            }
        }
    }

    #[test]
    fn separates_dimensions_and_custom_worlds_with_same_seed() {
        let overworld = derive_world_seed(42, "minecraft:overworld", "world");
        let nether = derive_world_seed(42, "minecraft:the_nether", "world_nether");
        let end = derive_world_seed(42, "minecraft:the_end", "world_the_end");
        let arena = derive_world_seed(42, "minecraft:overworld", "arena_1");

        assert_ne!(overworld, nether);
        assert_ne!(overworld, end);
        assert_ne!(nether, end);
        assert_ne!(overworld, arena);
    }

    #[test]
    fn spans_configured_range_smoothly_across_300_block_regions() {
        let config = ManaConfig::default();
        let seed = derive_world_seed(2027, "minecraft:overworld", "world");

        let mut min_seen = f32::INFINITY;
        let mut max_seen = f32::NEG_INFINITY;
        let mut sum = 0.0_f64;
        let mut count = 0_u64;
        let mut adjacent_delta_sum = 0.0_f64;
        let mut distant_delta_sum = 0.0_f64;
        let mut delta_pairs = 0_u64;

        for cx in -50..50 {
            for cz in -50..50 {
                let value = base_mana_for_cell(seed, cx, cz, &config);
                assert!(value.is_finite());
                assert!(
                    (config.min_base_mana..=config.max_base_mana).contains(&value),
                    "out of range: {value}"
                );
                min_seen = min_seen.min(value);
                max_seen = max_seen.max(value);
                sum += f64::from(value);
                count += 1;

                let neighbor = base_mana_for_cell(seed, cx + 1, cz, &config);
                let far = base_mana_for_cell(seed, cx + 10, cz, &config);
                adjacent_delta_sum += f64::from((value - neighbor).abs());
                distant_delta_sum += f64::from((value - far).abs());
                delta_pairs += 1;
            }
        }

        let mean = sum / count as f64;
        let midpoint = f64::from(config.min_base_mana + config.max_base_mana) * 0.5;
        assert!(
            (mean - midpoint).abs() < 25.0,
            "mean {mean} drifted too far from midpoint {midpoint}"
        );
        assert!(
            min_seen < config.min_base_mana + 40.0,
            "low end too compressed: min_seen={min_seen}"
        );
        assert!(
            max_seen > config.max_base_mana - 40.0,
            "high end too compressed: max_seen={max_seen}"
        );

        let avg_adjacent = adjacent_delta_sum / delta_pairs as f64;
        let avg_distant = distant_delta_sum / delta_pairs as f64;
        assert!(
            avg_adjacent * 3.0 < avg_distant,
            "expected smooth macro regions: avg_adjacent={avg_adjacent}, avg_distant={avg_distant}"
        );
    }

    #[test]
    fn handles_large_and_negative_coordinates_cleanly() {
        let config = ManaConfig::default();
        let seed = derive_world_seed(-987_654_321, "minecraft:overworld", "world");
        for (cx, cz) in [
            (-1_000_000, -1_000_000),
            (1_000_000, -500_000),
            (0, 0),
            (i32::MAX >> 4, i32::MIN >> 4),
        ] {
            let value = base_mana_for_cell(seed, cx, cz, &config);
            assert!(value.is_finite());
            assert!((config.min_base_mana..=config.max_base_mana).contains(&value));
        }
    }
}
