use pumpkin_plugin_api::ItemStack;

use super::config::{SalvageConfig, ScrapCollectorConfig};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PlannedSalvage {
    pub(crate) material: String,
    pub(crate) quantity: u8,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum SalvageCheck {
    Ready(PlannedSalvage),
    InvalidItem,
    LevelTooLow { required: u32 },
    DamagedLocked { required: u32 },
    TooDamaged,
}

/// Returns the Scrap Collector yield ratio in `[min_yield, max_yield]` for `level`.
pub(crate) fn yield_ratio(config: &ScrapCollectorConfig, level: u32) -> f64 {
    if config.max_level <= 1 {
        return config.max_yield;
    }
    let clamped = level.clamp(1, config.max_level);
    let progress = f64::from(clamped - 1) / f64::from(config.max_level - 1);
    (config.min_yield + (config.max_yield - config.min_yield) * progress)
        .clamp(config.min_yield, config.max_yield)
}

/// Evaluates whether an item can be salvaged at `level` and how many base materials it returns.
pub(crate) fn evaluate_salvage(
    config: &SalvageConfig,
    item_key: &str,
    count: u8,
    damage: i32,
    max_damage: i32,
    level: u32,
) -> SalvageCheck {
    if count != 1 {
        return SalvageCheck::InvalidItem;
    }
    let Some(entry) = config.item(item_key) else {
        return SalvageCheck::InvalidItem;
    };
    if level < entry.min_level {
        return SalvageCheck::LevelTooLow {
            required: entry.min_level,
        };
    }

    let ratio = yield_ratio(&config.scrap_collector, level);
    let quantity = if damage > 0 {
        if level < config.advanced_salvage.unlock_level {
            return SalvageCheck::DamagedLocked {
                required: config.advanced_salvage.unlock_level,
            };
        }
        if max_damage <= 0 || damage >= max_damage {
            return SalvageCheck::TooDamaged;
        }
        let durability_ratio = f64::from(max_damage - damage) / f64::from(max_damage);
        let computed = (f64::from(entry.max_quantity) * durability_ratio * ratio).floor() as u8;
        if computed == 0 {
            return SalvageCheck::TooDamaged;
        }
        computed.min(entry.max_quantity)
    } else {
        ((f64::from(entry.max_quantity) * ratio).floor() as u8).clamp(1, entry.max_quantity)
    };

    SalvageCheck::Ready(PlannedSalvage {
        material: entry.material.clone(),
        quantity,
    })
}

/// Evaluates an in-game `ItemStack` against `config` at `level`.
pub(crate) async fn plan_salvage(
    config: &SalvageConfig,
    stack: &ItemStack,
    level: u32,
) -> SalvageCheck {
    let count = stack.get_count().await;
    if count != 1 {
        return SalvageCheck::InvalidItem;
    }
    let key = stack.get_registry_key().await;
    let Some(entry) = config.item(&key) else {
        return SalvageCheck::InvalidItem;
    };
    // Skip durability host calls whose result cannot change the outcome at this level.
    let damage = if level >= entry.min_level {
        stack.get_damage().await
    } else {
        0
    };
    let max_damage = if damage > 0 && level >= config.advanced_salvage.unlock_level {
        stack.get_max_damage().await
    } else {
        0
    };
    evaluate_salvage(config, &key, count, damage, max_damage, level)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn default_config() -> SalvageConfig {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-salvage-calc-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));
        let config = SalvageConfig::load(&path).unwrap();
        fs::remove_file(&path).unwrap();
        config
    }

    #[test]
    fn yield_ratio_scales_linearly_to_max_level() {
        let config = ScrapCollectorConfig::default();
        assert!((yield_ratio(&config, 0) - 0.25).abs() < 1e-9);
        assert!((yield_ratio(&config, 1) - 0.25).abs() < 1e-9);
        assert!((yield_ratio(&config, 100) - 1.0).abs() < 1e-9);
        assert!((yield_ratio(&config, 250) - 1.0).abs() < 1e-9);

        let single_level = ScrapCollectorConfig {
            max_level: 1,
            min_yield: 0.25,
            max_yield: 1.0,
        };
        assert!((yield_ratio(&single_level, 1) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn undamaged_items_scale_and_return_at_least_one_material() {
        let config = default_config();
        assert_eq!(
            evaluate_salvage(&config, "minecraft:iron_chestplate", 1, 0, 240, 1),
            SalvageCheck::Ready(PlannedSalvage {
                material: "minecraft:iron_ingot".into(),
                quantity: 2,
            })
        );
        assert_eq!(
            evaluate_salvage(&config, "minecraft:iron_chestplate", 1, 0, 240, 100),
            SalvageCheck::Ready(PlannedSalvage {
                material: "minecraft:iron_ingot".into(),
                quantity: 8,
            })
        );
        // Single-material undamaged items still return 1 material at Lv.1.
        assert_eq!(
            evaluate_salvage(&config, "minecraft:iron_shovel", 1, 0, 250, 1),
            SalvageCheck::Ready(PlannedSalvage {
                material: "minecraft:iron_ingot".into(),
                quantity: 1,
            })
        );
    }

    #[test]
    fn enforces_item_tier_level_requirements_and_netherite_cap() {
        let config = default_config();
        assert_eq!(
            evaluate_salvage(&config, "minecraft:diamond_pickaxe", 1, 0, 1561, 4),
            SalvageCheck::LevelTooLow { required: 5 }
        );
        assert_eq!(
            evaluate_salvage(&config, "minecraft:diamond_pickaxe", 1, 0, 1561, 5),
            SalvageCheck::Ready(PlannedSalvage {
                material: "minecraft:diamond".into(),
                quantity: 1,
            })
        );
        assert_eq!(
            evaluate_salvage(&config, "minecraft:netherite_chestplate", 1, 0, 592, 9),
            SalvageCheck::LevelTooLow { required: 10 }
        );
        assert_eq!(
            evaluate_salvage(&config, "minecraft:netherite_chestplate", 1, 0, 592, 100),
            SalvageCheck::Ready(PlannedSalvage {
                material: "minecraft:netherite_ingot".into(),
                quantity: 1,
            })
        );
    }

    #[test]
    fn advanced_salvage_gates_damaged_items_and_rejects_zero_yield() {
        let config = default_config();
        assert_eq!(
            evaluate_salvage(&config, "minecraft:iron_chestplate", 1, 50, 240, 34),
            SalvageCheck::DamagedLocked { required: 35 }
        );
        // At Lv.100, half-damaged chestplate returns 4 iron ingots.
        assert_eq!(
            evaluate_salvage(&config, "minecraft:iron_chestplate", 1, 120, 240, 100),
            SalvageCheck::Ready(PlannedSalvage {
                material: "minecraft:iron_ingot".into(),
                quantity: 4,
            })
        );
        // At Lv.35 (yield ~0.5075), 50% damaged chestplate returns floor(8 * 0.5 * 0.5075) = 2.
        assert_eq!(
            evaluate_salvage(&config, "minecraft:iron_chestplate", 1, 120, 240, 35),
            SalvageCheck::Ready(PlannedSalvage {
                material: "minecraft:iron_ingot".into(),
                quantity: 2,
            })
        );
        // Heavily damaged item yielding 0 materials is rejected as too damaged.
        assert_eq!(
            evaluate_salvage(&config, "minecraft:iron_pickaxe", 1, 230, 250, 100),
            SalvageCheck::TooDamaged
        );
        // Damaged single-material Netherite item yields 0 and is rejected.
        assert_eq!(
            evaluate_salvage(&config, "minecraft:netherite_sword", 1, 1, 2031, 100),
            SalvageCheck::TooDamaged
        );
        // Stacked or unknown items are invalid.
        assert_eq!(
            evaluate_salvage(&config, "minecraft:iron_sword", 2, 0, 250, 100),
            SalvageCheck::InvalidItem
        );
        assert_eq!(
            evaluate_salvage(&config, "minecraft:dirt", 1, 0, 0, 100),
            SalvageCheck::InvalidItem
        );
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_salvage_and_arcane() {
        use std::hint::black_box;
        use std::time::Instant;

        use pumpkin_plugin_api::Enchantment;
        use pumpkin_plugin_api::item_stack::EnchantmentValue;

        use crate::skills::salvage::arcane;

        let config = default_config();
        let items = [
            ("minecraft:iron_chestplate", 0, 240),
            ("minecraft:iron_chestplate", 120, 240),
            ("minecraft:diamond_pickaxe", 0, 1561),
            ("minecraft:diamond_sword", 400, 1561),
            ("minecraft:netherite_leggings", 0, 555),
            ("minecraft:golden_helmet", 10, 77),
            ("minecraft:dirt", 0, 0),
        ];

        let t_eval = Instant::now();
        let mut ready_qty = 0u64;
        for i in 0u32..50_000 {
            let (key, dmg, max_dmg) = items[(i as usize) % items.len()];
            let level = (i % 100) + 1;
            if let SalvageCheck::Ready(plan) =
                evaluate_salvage(&config, key, 1, dmg, max_dmg, level)
            {
                ready_qty += u64::from(plan.quantity);
            }
        }
        black_box(ready_qty);
        let eval_elapsed = t_eval.elapsed();

        let enchants = [
            EnchantmentValue {
                enchantment: Enchantment::Sharpness,
                level: 5,
            },
            EnchantmentValue {
                enchantment: Enchantment::Unbreaking,
                level: 3,
            },
            EnchantmentValue {
                enchantment: Enchantment::Looting,
                level: 3,
            },
            EnchantmentValue {
                enchantment: Enchantment::Mending,
                level: 1,
            },
            EnchantmentValue {
                enchantment: Enchantment::VanishingCurse,
                level: 1,
            },
        ];

        let t_arcane = Instant::now();
        let mut total_tags = 0usize;
        for i in 0u32..20_000 {
            let level = (i % 100) + 1;
            let extracted =
                arcane::extract_enchantments(&config.arcane_salvage, &enchants, level, || {
                    fastrand::f64()
                });
            if !extracted.is_empty() {
                let nbt = arcane::build_enchanted_book_nbt(&extracted);
                total_tags += nbt.tags.len();
            }
        }
        black_box(total_tags);
        let arcane_elapsed = t_arcane.elapsed();

        println!(
            "[BENCH] salvage_300ccu: 50k_evaluate={:?}, 20k_arcane_extract+nbt={:?}",
            eval_elapsed, arcane_elapsed
        );
    }
}
