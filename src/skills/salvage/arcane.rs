use pumpkin_plugin_api::common::{NbtEntry, NbtTag, NbtTree};
use pumpkin_plugin_api::item_stack::EnchantmentValue;
use pumpkin_plugin_api::{Enchantment, ItemStack};

use super::config::ArcaneSalvageConfig;

const MAX_ENCHANTMENT_COMPONENT_LEVEL: u32 = 255;

/// Chance to extract an enchantment at its full level for `level`.
pub(crate) fn full_extract_chance(config: &ArcaneSalvageConfig, level: u32) -> f64 {
    scaled_chance(
        config.unlock_level,
        config.max_level,
        config.base_full_chance,
        config.max_full_chance,
        level,
    )
}

/// Chance to extract an enchantment at one level lower (for enchantments above level 1) for `level`.
pub(crate) fn partial_extract_chance(config: &ArcaneSalvageConfig, level: u32) -> f64 {
    scaled_chance(
        config.unlock_level,
        config.max_level,
        config.base_partial_chance,
        config.max_partial_chance,
        level,
    )
}

fn scaled_chance(unlock_level: u32, max_level: u32, base: f64, max: f64, level: u32) -> f64 {
    if level < unlock_level {
        return 0.0;
    }
    if max_level <= unlock_level {
        return max;
    }
    let clamped = level.clamp(unlock_level, max_level);
    let progress = f64::from(clamped - unlock_level) / f64::from(max_level - unlock_level);
    (base + (max - base) * progress).clamp(base, max)
}

pub(crate) const fn is_curse(enchantment: Enchantment) -> bool {
    matches!(
        enchantment,
        Enchantment::BindingCurse | Enchantment::VanishingCurse
    )
}

/// Rolls independently per enchantment on a salvaged item and returns the enchantments to store on
/// the resulting Enchanted Book.
///
/// Each enchantment draws one uniform `roll` in `[0, 1)`:
/// - `roll < full`: extracted at full level
/// - `roll < full + partial`: extracted at `level - 1` (only when original level > 1)
/// - otherwise: lost
pub(crate) fn extract_enchantments(
    config: &ArcaneSalvageConfig,
    enchantments: &[EnchantmentValue],
    level: u32,
    mut next_roll: impl FnMut() -> f64,
) -> Vec<EnchantmentValue> {
    if level < config.unlock_level || enchantments.is_empty() {
        return Vec::new();
    }
    let full = full_extract_chance(config, level);
    let partial_cutoff = (full + partial_extract_chance(config, level)).min(1.0);
    let mut extracted = Vec::new();
    for entry in enchantments {
        if entry.level == 0 || (!config.extract_curses && is_curse(entry.enchantment)) {
            continue;
        }
        let roll = next_roll();
        if roll < full {
            extracted.push(EnchantmentValue {
                enchantment: entry.enchantment,
                level: entry.level.min(MAX_ENCHANTMENT_COMPONENT_LEVEL),
            });
        } else if roll < partial_cutoff && entry.level > 1 {
            extracted.push(EnchantmentValue {
                enchantment: entry.enchantment,
                level: (entry.level - 1).min(MAX_ENCHANTMENT_COMPONENT_LEVEL),
            });
        }
    }
    extracted
}

/// Exhaustive vanilla Minecraft registry key for every WIT `Enchantment` variant.
pub(crate) const fn enchantment_registry_key(enchantment: Enchantment) -> &'static str {
    match enchantment {
        Enchantment::AquaAffinity => "minecraft:aqua_affinity",
        Enchantment::BaneOfArthropods => "minecraft:bane_of_arthropods",
        Enchantment::BindingCurse => "minecraft:binding_curse",
        Enchantment::BlastProtection => "minecraft:blast_protection",
        Enchantment::Breach => "minecraft:breach",
        Enchantment::Channeling => "minecraft:channeling",
        Enchantment::Density => "minecraft:density",
        Enchantment::DepthStrider => "minecraft:depth_strider",
        Enchantment::Efficiency => "minecraft:efficiency",
        Enchantment::FeatherFalling => "minecraft:feather_falling",
        Enchantment::FireAspect => "minecraft:fire_aspect",
        Enchantment::FireProtection => "minecraft:fire_protection",
        Enchantment::Flame => "minecraft:flame",
        Enchantment::Fortune => "minecraft:fortune",
        Enchantment::FrostWalker => "minecraft:frost_walker",
        Enchantment::Impaling => "minecraft:impaling",
        Enchantment::Infinity => "minecraft:infinity",
        Enchantment::Knockback => "minecraft:knockback",
        Enchantment::Looting => "minecraft:looting",
        Enchantment::Loyalty => "minecraft:loyalty",
        Enchantment::LuckOfTheSea => "minecraft:luck_of_the_sea",
        Enchantment::Lunge => "minecraft:lunge",
        Enchantment::Lure => "minecraft:lure",
        Enchantment::Mending => "minecraft:mending",
        Enchantment::Multishot => "minecraft:multishot",
        Enchantment::Piercing => "minecraft:piercing",
        Enchantment::Power => "minecraft:power",
        Enchantment::ProjectileProtection => "minecraft:projectile_protection",
        Enchantment::Protection => "minecraft:protection",
        Enchantment::Punch => "minecraft:punch",
        Enchantment::QuickCharge => "minecraft:quick_charge",
        Enchantment::Respiration => "minecraft:respiration",
        Enchantment::Riptide => "minecraft:riptide",
        Enchantment::Sharpness => "minecraft:sharpness",
        Enchantment::SilkTouch => "minecraft:silk_touch",
        Enchantment::Smite => "minecraft:smite",
        Enchantment::SoulSpeed => "minecraft:soul_speed",
        Enchantment::SweepingEdge => "minecraft:sweeping_edge",
        Enchantment::SwiftSneak => "minecraft:swift_sneak",
        Enchantment::Thorns => "minecraft:thorns",
        Enchantment::Unbreaking => "minecraft:unbreaking",
        Enchantment::VanishingCurse => "minecraft:vanishing_curse",
        Enchantment::WindBurst => "minecraft:wind_burst",
    }
}

/// Builds an `NbtTree` for a `minecraft:enchanted_book` carrying `minecraft:stored_enchantments`.
///
/// Pumpkin's `ItemStack::add_enchantment` writes `DataComponent::Enchantments`, which does not
/// populate `StoredEnchantments` on enchanted books; constructing via `ItemStack::from_nbt`
/// routes through Pumpkin's `StoredEnchantmentsImpl::read_data`.
pub(crate) fn build_enchanted_book_nbt(enchantments: &[EnchantmentValue]) -> NbtTree {
    let mut tags = Vec::with_capacity(enchantments.len() + 5);

    let mut stored_entries = Vec::with_capacity(enchantments.len());
    for entry in enchantments {
        let level_idx = tags.len() as u32;
        tags.push(NbtTag::Int(
            entry.level.clamp(1, MAX_ENCHANTMENT_COMPONENT_LEVEL) as i32,
        ));
        stored_entries.push(NbtEntry {
            key: enchantment_registry_key(entry.enchantment).to_owned(),
            value: level_idx,
        });
    }

    let stored_compound_idx = tags.len() as u32;
    tags.push(NbtTag::Compound(stored_entries));

    let components_idx = tags.len() as u32;
    tags.push(NbtTag::Compound(vec![NbtEntry {
        key: "minecraft:stored_enchantments".to_owned(),
        value: stored_compound_idx,
    }]));

    let id_idx = tags.len() as u32;
    tags.push(NbtTag::StringTag("minecraft:enchanted_book".to_owned()));

    let count_idx = tags.len() as u32;
    tags.push(NbtTag::Int(1));

    let root = tags.len() as u32;
    tags.push(NbtTag::Compound(vec![
        NbtEntry {
            key: "id".to_owned(),
            value: id_idx,
        },
        NbtEntry {
            key: "count".to_owned(),
            value: count_idx,
        },
        NbtEntry {
            key: "components".to_owned(),
            value: components_idx,
        },
    ]));

    NbtTree { root, tags }
}

/// Builds an `ItemStack` of `minecraft:enchanted_book` with `enchantments` in `StoredEnchantments`.
pub(crate) fn build_enchanted_book(enchantments: &[EnchantmentValue]) -> Option<ItemStack> {
    if enchantments.is_empty() {
        return None;
    }
    let tree = build_enchanted_book_nbt(enchantments);
    let book = ItemStack::from_nbt(&tree);
    if book.is_none() {
        tracing::error!("Failed to build enchanted book from NBT for Arcane Salvage");
    }
    book
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arcane_chances_unlock_and_scale_linearly() {
        let config = ArcaneSalvageConfig::default();
        assert_eq!(full_extract_chance(&config, 14), 0.0);
        assert_eq!(partial_extract_chance(&config, 14), 0.0);
        assert!((full_extract_chance(&config, 15) - 0.05).abs() < 1e-9);
        assert!((partial_extract_chance(&config, 15) - 0.05).abs() < 1e-9);
        assert!((full_extract_chance(&config, 100) - 0.35).abs() < 1e-9);
        assert!((partial_extract_chance(&config, 100) - 0.20).abs() < 1e-9);
        assert!((full_extract_chance(&config, 150) - 0.35).abs() < 1e-9);
    }

    #[test]
    fn extracts_full_partial_skips_level_one_partial_and_filters_curses() {
        let config = ArcaneSalvageConfig::default();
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
                enchantment: Enchantment::Mending,
                level: 1,
            },
            EnchantmentValue {
                enchantment: Enchantment::VanishingCurse,
                level: 1,
            },
            EnchantmentValue {
                enchantment: Enchantment::Looting,
                level: 3,
            },
        ];

        // Locked below unlock_level.
        assert!(extract_enchantments(&config, &enchants, 14, || 0.0).is_empty());

        // At Lv.100: full = 0.35, partial cutoff = 0.55.
        // Rolls for the 4 non-curse enchants:
        // - Sharpness V: 0.10 -> full (V)
        // - Unbreaking III: 0.40 -> partial (II)
        // - Mending I: 0.40 -> partial fails because level == 1
        // - VanishingCurse: skipped without consuming roll
        // - Looting III: 0.80 -> lost
        let mut rolls = [0.10, 0.40, 0.40, 0.80].into_iter();
        let extracted: Vec<_> =
            extract_enchantments(&config, &enchants, 100, || rolls.next().unwrap_or(1.0))
                .into_iter()
                .map(|entry| (entry.enchantment, entry.level))
                .collect();
        assert_eq!(
            extracted,
            vec![(Enchantment::Sharpness, 5), (Enchantment::Unbreaking, 2)]
        );
        assert_eq!(rolls.next(), None);

        // Enabling extract_curses allows curses on full rolls.
        let with_curses = ArcaneSalvageConfig {
            extract_curses: true,
            ..config
        };
        let extracted: Vec<_> = extract_enchantments(
            &with_curses,
            &[EnchantmentValue {
                enchantment: Enchantment::BindingCurse,
                level: 1,
            }],
            100,
            || 0.0,
        )
        .into_iter()
        .map(|entry| (entry.enchantment, entry.level))
        .collect();
        assert_eq!(extracted, vec![(Enchantment::BindingCurse, 1)]);
    }

    #[test]
    fn builds_valid_stored_enchantments_nbt_tree() {
        let tree = build_enchanted_book_nbt(&[
            EnchantmentValue {
                enchantment: Enchantment::Sharpness,
                level: 5,
            },
            EnchantmentValue {
                enchantment: Enchantment::Mending,
                level: 1,
            },
        ]);
        let NbtTag::Compound(root_entries) = &tree.tags[tree.root as usize] else {
            panic!("root must be compound");
        };
        let find = |entries: &[NbtEntry], key: &str| {
            entries
                .iter()
                .find(|entry| entry.key == key)
                .map(|entry| &tree.tags[entry.value as usize])
                .unwrap()
        };
        assert!(matches!(
            find(root_entries, "id"),
            NbtTag::StringTag(id) if id == "minecraft:enchanted_book"
        ));
        assert!(matches!(find(root_entries, "count"), NbtTag::Int(1)));

        let NbtTag::Compound(components) = find(root_entries, "components") else {
            panic!("components must be compound");
        };
        let NbtTag::Compound(stored) = find(components, "minecraft:stored_enchantments") else {
            panic!("stored_enchantments must be compound");
        };
        assert!(matches!(
            find(stored, "minecraft:sharpness"),
            NbtTag::Int(5)
        ));
        assert!(matches!(find(stored, "minecraft:mending"), NbtTag::Int(1)));
    }
}
