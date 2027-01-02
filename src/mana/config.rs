//! Configuration loading, validation, and coordinate/multiplier helpers for the mana grid.

use std::path::Path;
use std::time::Duration;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use crate::config;

const DEFAULT_CONFIG: &str = include_str!("../../config/mana.toml");

const MIN_CELL_SIZE: u32 = 1;
const MAX_CELL_SIZE: u32 = 256;
const MIN_OCTAVES: u8 = 1;
const MAX_OCTAVES: u8 = 8;

/// Global configuration for the ambient mana grid, loaded from `mana.toml`.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct ManaConfig {
    /// Edge length of one square mana cell in blocks (power of two in `1..=256`).
    pub(crate) cell_size: u32,
    /// Primary spatial wavelength of the mana noise field in blocks.
    pub(crate) wavelength: f64,
    /// Number of FBM octaves combined to form the baseline distribution.
    pub(crate) octaves: u8,
    /// Amplitude decay factor applied to each subsequent FBM octave (`0.0..=1.0`).
    pub(crate) persistence: f64,
    /// Frequency multiplier applied to each subsequent FBM octave (`>= 1.0`).
    pub(crate) lacunarity: f64,
    /// Lowest possible baseline mana capacity for a cell.
    pub(crate) min_base_mana: f32,
    /// Highest possible baseline mana capacity for a cell.
    pub(crate) max_base_mana: f32,
    /// Default recovery speed in mana per second once cooldown expires.
    pub(crate) default_regen_per_sec: f32,
    /// Default cooldown duration in seconds before recovery starts after consumption.
    pub(crate) default_cooldown_secs: f32,
    /// Player MP regen multiplier when a cell's current mana is `0.0`.
    pub(crate) min_regen_multiplier: f32,
    /// Player MP regen multiplier when a cell's current mana reaches `max_base_mana`.
    pub(crate) max_regen_multiplier: f32,
}

impl Default for ManaConfig {
    fn default() -> Self {
        Self {
            cell_size: 16,
            wavelength: 300.0,
            octaves: 2,
            persistence: 0.35,
            lacunarity: 2.0,
            min_base_mana: 100.0,
            max_base_mana: 500.0,
            default_regen_per_sec: 1.0,
            default_cooldown_secs: 5.0,
            min_regen_multiplier: 1.0,
            max_regen_multiplier: 2.0,
        }
    }
}

impl ManaConfig {
    /// Loads and validates `mana.toml`, backing up and restoring defaults on invalid input.
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |loaded: Self| {
            loaded.validate()?;
            Ok(loaded)
        })
    }

    /// Right-shift amount corresponding to `cell_size` (exact because `cell_size` is a power of two).
    #[inline]
    pub(crate) const fn cell_shift(&self) -> u32 {
        self.cell_size.trailing_zeros()
    }

    /// Converts a world block coordinate (`x` or `z`) to its owning cell coordinate.
    #[inline]
    pub(crate) const fn block_to_cell(&self, block_coord: i32) -> i32 {
        // Signed arithmetic right shift matches Euclidean division by a power of two.
        block_coord >> self.cell_shift()
    }

    /// Returns the world-space center coordinate of a cell along one axis.
    #[inline]
    pub(crate) fn cell_center(&self, cell_coord: i32) -> f64 {
        (f64::from(cell_coord) + 0.5) * f64::from(self.cell_size)
    }

    /// Returns the inclusive `(min_block, max_block)` span covered by `cell_coord` along one axis.
    #[cfg(any(debug_assertions, test))]
    #[inline]
    pub(crate) fn cell_block_span(&self, cell_coord: i32) -> (i64, i64) {
        let size = i64::from(self.cell_size);
        let start = i64::from(cell_coord) * size;
        (start, start + size - 1)
    }

    /// Returns the configured default cooldown as a [`Duration`].
    #[inline]
    pub(crate) fn default_cooldown(&self) -> Duration {
        let secs = if self.default_cooldown_secs.is_finite() {
            self.default_cooldown_secs.max(0.0)
        } else {
            0.0
        };
        Duration::from_secs_f32(secs)
    }

    /// Maps a cell's absolute current mana onto `[min_regen_multiplier, max_regen_multiplier]`.
    #[inline]
    pub(crate) fn regen_multiplier(&self, current_mana: f32) -> f32 {
        if !current_mana.is_finite() || self.max_base_mana <= 0.0 {
            return self.min_regen_multiplier;
        }
        let ratio = (current_mana / self.max_base_mana).clamp(0.0, 1.0);
        self.min_regen_multiplier + (self.max_regen_multiplier - self.min_regen_multiplier) * ratio
    }

    fn validate(&self) -> std::result::Result<(), String> {
        if !(MIN_CELL_SIZE..=MAX_CELL_SIZE).contains(&self.cell_size)
            || !self.cell_size.is_power_of_two()
        {
            return Err(format!(
                "cell_size must be a power of 2 in {MIN_CELL_SIZE}..={MAX_CELL_SIZE}"
            ));
        }
        if !self.wavelength.is_finite() || self.wavelength <= 0.0 {
            return Err("wavelength must be a finite number greater than 0.0".into());
        }
        if !(MIN_OCTAVES..=MAX_OCTAVES).contains(&self.octaves) {
            return Err(format!("octaves must be in {MIN_OCTAVES}..={MAX_OCTAVES}"));
        }
        if !self.persistence.is_finite() || !(0.0..=1.0).contains(&self.persistence) {
            return Err("persistence must be a finite number from 0.0 to 1.0".into());
        }
        if !self.lacunarity.is_finite() || self.lacunarity < 1.0 {
            return Err("lacunarity must be a finite number of at least 1.0".into());
        }
        if !self.min_base_mana.is_finite() || self.min_base_mana <= 0.0 {
            return Err("min_base_mana must be a finite number greater than 0.0".into());
        }
        if !self.max_base_mana.is_finite() || self.max_base_mana < self.min_base_mana {
            return Err("max_base_mana must be a finite number >= min_base_mana".into());
        }
        if !self.default_regen_per_sec.is_finite() || self.default_regen_per_sec <= 0.0 {
            return Err("default_regen_per_sec must be a finite number greater than 0.0".into());
        }
        if !self.default_cooldown_secs.is_finite() || self.default_cooldown_secs < 0.0 {
            return Err("default_cooldown_secs must be a finite number >= 0.0".into());
        }
        if !self.min_regen_multiplier.is_finite() || self.min_regen_multiplier < 0.0 {
            return Err("min_regen_multiplier must be a finite number >= 0.0".into());
        }
        if !self.max_regen_multiplier.is_finite()
            || self.max_regen_multiplier < self.min_regen_multiplier
        {
            return Err(
                "max_regen_multiplier must be a finite number >= min_regen_multiplier".into(),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn loads_default_mana_config_matching_struct_defaults() {
        let parsed: ManaConfig = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert!(parsed.validate().is_ok());
        assert_eq!(parsed, ManaConfig::default());
    }

    #[test]
    fn rejects_invalid_config_values() {
        for invalid in [
            "cell_size = 0",
            "cell_size = 3",
            "cell_size = 15",
            "cell_size = 512",
            "wavelength = 0.0",
            "wavelength = -10.0",
            "wavelength = nan",
            "wavelength = inf",
            "octaves = 0",
            "octaves = 9",
            "persistence = -0.1",
            "persistence = 1.1",
            "persistence = nan",
            "lacunarity = 0.5",
            "lacunarity = inf",
            "min_base_mana = 0.0",
            "min_base_mana = -5.0",
            "min_base_mana = 600.0\nmax_base_mana = 500.0",
            "max_base_mana = inf",
            "default_regen_per_sec = 0.0",
            "default_regen_per_sec = -1.0",
            "default_cooldown_secs = -0.5",
            "default_cooldown_secs = nan",
            "min_regen_multiplier = -0.1",
            "min_regen_multiplier = 2.5\nmax_regen_multiplier = 2.0",
            "max_regen_multiplier = inf",
        ] {
            let parsed: ManaConfig = toml::from_str(invalid).unwrap();
            assert!(parsed.validate().is_err(), "expected error for: {invalid}");
        }
    }

    #[test]
    fn restores_defaults_and_backs_up_invalid_file() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-mana-config-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "cell_size = 12\n").unwrap();
        let loaded = ManaConfig::load(&path).unwrap();
        assert_eq!(loaded, ManaConfig::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        let backup = path.with_added_extension("bak");
        assert_eq!(fs::read_to_string(&backup).unwrap(), "cell_size = 12\n");
        fs::remove_file(backup).unwrap();
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn maps_positive_and_negative_block_coords_to_cells() {
        let config = ManaConfig::default();
        assert_eq!(config.block_to_cell(0), 0);
        assert_eq!(config.block_to_cell(15), 0);
        assert_eq!(config.block_to_cell(16), 1);
        assert_eq!(config.block_to_cell(-1), -1);
        assert_eq!(config.block_to_cell(-16), -1);
        assert_eq!(config.block_to_cell(-17), -2);
        assert_eq!(config.cell_block_span(0), (0, 15));
        assert_eq!(config.cell_block_span(-1), (-16, -1));
        assert!((config.cell_center(0) - 8.0).abs() < 1e-9);
        assert!((config.cell_center(-1) - (-8.0)).abs() < 1e-9);
    }

    #[test]
    fn maps_absolute_mana_linearly_to_regen_multiplier() {
        let config = ManaConfig::default();
        assert!((config.regen_multiplier(-50.0) - 1.0).abs() < 1e-6);
        assert!((config.regen_multiplier(0.0) - 1.0).abs() < 1e-6);
        assert!((config.regen_multiplier(100.0) - 1.2).abs() < 1e-6);
        assert!((config.regen_multiplier(250.0) - 1.5).abs() < 1e-6);
        assert!((config.regen_multiplier(500.0) - 2.0).abs() < 1e-6);
        assert!((config.regen_multiplier(999.0) - 2.0).abs() < 1e-6);
        assert!((config.regen_multiplier(f32::NAN) - 1.0).abs() < 1e-6);
    }
}
