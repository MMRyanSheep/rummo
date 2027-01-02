use pumpkin_plugin_api::item_stack::EnchantmentValue;
use pumpkin_plugin_api::wit::pumpkin::plugin::data_components::DataComponent;
use pumpkin_plugin_api::{Enchantment, ItemStack};

use crate::keys::RegistryKey;

const REPAIR_DIVISOR: i32 = 4;
const MAX_BONUS_LEVEL: u32 = 100;
const MIN_REPAIR_BONUS: f64 = 0.001;
const MAX_REPAIR_BONUS: f64 = 2.0;
pub(crate) const DOUBLE_REPAIR_MIN_LEVEL: u32 = 40;
const DOUBLE_REPAIR_MIN_CHANCE: f64 = 0.4;
pub(crate) const ENCHANT_UPGRADE_MIN_LEVEL: u32 = 100;
const ENCHANT_UPGRADE_CHANCE: f64 = 0.01;
const VANILLA_COMPONENT_MAX_LEVEL: u32 = 255;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RepairMaterial {
    Planks,
    Stone,
    CopperIngot,
    IronIngot,
    GoldIngot,
    Diamond,
    NetheriteIngot,
}

impl RepairMaterial {
    /// Forging experience per restored durability point.
    fn exp_factor(self) -> f64 {
        match self {
            Self::GoldIngot => 0.3,
            Self::Planks => 0.6,
            Self::Stone => 1.3,
            Self::CopperIngot => 2.0,
            Self::IronIngot => 2.5,
            Self::Diamond => 5.0,
            Self::NetheriteIngot => 6.0,
        }
    }

    pub(crate) fn matches<'a>(self, key: impl Into<RegistryKey<'a>>) -> bool {
        let Some(id) = key.into().vanilla() else {
            return false;
        };
        match self {
            Self::Planks => matches!(
                id,
                "oak_planks"
                    | "spruce_planks"
                    | "birch_planks"
                    | "jungle_planks"
                    | "acacia_planks"
                    | "dark_oak_planks"
                    | "mangrove_planks"
                    | "cherry_planks"
                    | "pale_oak_planks"
                    | "poplar_planks"
                    | "bamboo_planks"
                    | "crimson_planks"
                    | "warped_planks"
            ),
            Self::Stone => matches!(id, "cobblestone" | "cobbled_deepslate" | "blackstone"),
            Self::CopperIngot => id == "copper_ingot",
            Self::IronIngot => id == "iron_ingot",
            Self::GoldIngot => id == "gold_ingot",
            Self::Diamond => id == "diamond",
            Self::NetheriteIngot => id == "netherite_ingot",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ToolSpec {
    pub(crate) max_damage: i32,
    pub(crate) material: RepairMaterial,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RepairPlan {
    pub(crate) consumed: u8,
    pub(crate) new_damage: i32,
    /// Durability points restored by this repair.
    pub(crate) restored: i32,
}

/// Vanilla max durability and repair material for all pickaxes, axes, and swords.
pub(crate) fn tool_spec<'a>(key: impl Into<RegistryKey<'a>>) -> Option<ToolSpec> {
    let (max_damage, material) = match key.into().vanilla()? {
        "wooden_pickaxe" | "wooden_axe" | "wooden_sword" => (59, RepairMaterial::Planks),
        "stone_pickaxe" | "stone_axe" | "stone_sword" => (131, RepairMaterial::Stone),
        "copper_pickaxe" | "copper_axe" | "copper_sword" => (190, RepairMaterial::CopperIngot),
        "iron_pickaxe" | "iron_axe" | "iron_sword" => (250, RepairMaterial::IronIngot),
        "golden_pickaxe" | "golden_axe" | "golden_sword" => (32, RepairMaterial::GoldIngot),
        "diamond_pickaxe" | "diamond_axe" | "diamond_sword" => (1561, RepairMaterial::Diamond),
        "netherite_pickaxe" | "netherite_axe" | "netherite_sword" => {
            (2031, RepairMaterial::NetheriteIngot)
        }
        _ => return None,
    };
    Some(ToolSpec {
        max_damage,
        material,
    })
}

/// Forging repair bonus, rising linearly from +0.1% at level 1 to +200% at level 100.
pub(crate) fn repair_bonus(level: u32) -> f64 {
    let level = level.clamp(1, MAX_BONUS_LEVEL);
    MIN_REPAIR_BONUS
        + (MAX_REPAIR_BONUS - MIN_REPAIR_BONUS) * f64::from(level - 1)
            / f64::from(MAX_BONUS_LEVEL - 1)
}

/// Chance to double the restored durability: 0 below level 40, then 40% rising linearly to 100% at level 100.
pub(crate) fn double_repair_chance(level: u32) -> f64 {
    if level < DOUBLE_REPAIR_MIN_LEVEL {
        return 0.0;
    }
    let level = level.min(MAX_BONUS_LEVEL);
    DOUBLE_REPAIR_MIN_CHANCE
        + (1.0 - DOUBLE_REPAIR_MIN_CHANCE) * f64::from(level - DOUBLE_REPAIR_MIN_LEVEL)
            / f64::from(MAX_BONUS_LEVEL - DOUBLE_REPAIR_MIN_LEVEL)
}

/// Chance to upgrade one random enchantment on repair: 1% from level 100.
pub(crate) fn enchant_upgrade_chance(level: u32) -> f64 {
    if level >= ENCHANT_UPGRADE_MIN_LEVEL {
        ENCHANT_UPGRADE_CHANCE
    } else {
        0.0
    }
}

/// Computes anvil material repair: each unit restores `floor(max_damage / 4)` durability plus the level bonus,
/// doubled when `roll` (a uniform value in `[0, 1)`) falls under the level's double-repair chance.
pub(crate) fn calculate_repair(
    max_damage: i32,
    damage: i32,
    material_count: u8,
    level: u32,
    roll: f64,
) -> Option<RepairPlan> {
    if max_damage <= 0 || damage <= 0 || material_count == 0 {
        return None;
    }
    let base_per_unit = f64::from(max_damage / REPAIR_DIVISOR);
    let mut repair_per_unit = ((base_per_unit * (1.0 + repair_bonus(level))) as i32).max(1);
    if roll < double_repair_chance(level) {
        repair_per_unit = repair_per_unit.saturating_mul(2);
    }
    let mut remaining_damage = damage;
    let mut consumed = 0u8;
    while remaining_damage > 0 && consumed < material_count {
        remaining_damage = (remaining_damage - repair_per_unit).max(0);
        consumed += 1;
    }
    Some(RepairPlan {
        consumed,
        new_damage: remaining_damage,
        restored: damage - remaining_damage,
    })
}

/// Forging experience for a repair: restored durability times the material factor, rounded.
pub(crate) fn repair_experience(material: RepairMaterial, restored: i32) -> u32 {
    (f64::from(restored.max(0)) * material.exp_factor()).round() as u32
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PlannedRepair {
    pub(crate) plan: RepairPlan,
    pub(crate) material: RepairMaterial,
    pub(crate) material_count: u8,
}

/// Plans a tool-plus-material repair for the two forging input stacks.
pub(crate) async fn plan_repair(
    first: &ItemStack,
    second: &ItemStack,
    level: u32,
) -> Option<PlannedRepair> {
    if first.get_count().await != 1 {
        return None;
    }
    let spec = tool_spec(&first.get_registry_key().await)?;
    let second_key = second.get_registry_key().await;
    if !spec.material.matches(&second_key) {
        return None;
    }
    let (damage, max_damage_override) = read_durability_components(first).await?;
    let max_damage = max_damage_override.unwrap_or(spec.max_damage);
    let material_count = second.get_count().await;
    let plan = calculate_repair(max_damage, damage, material_count, level, fastrand::f64())?;
    Some(PlannedRepair {
        plan,
        material: spec.material,
        material_count,
    })
}

/// Clones `original` with all non-damage components preserved and `new_damage` applied.
pub(crate) async fn build_repaired_stack(original: &ItemStack, new_damage: i32) -> ItemStack {
    let repaired = original.clone().await;
    if new_damage > 0 {
        repaired
            .set_component(DataComponent::Damage, encode_varint(new_damage))
            .await;
    } else {
        repaired.remove_component(DataComponent::Damage).await;
    }
    repaired
}

/// Maximum effective vanilla level for each enchantment (up to the 255 data-component limit,
/// capped lower where higher levels have no further effect or break vanilla mechanics).
pub(crate) fn vanilla_max_enchantment_level(enchantment: Enchantment) -> u32 {
    match enchantment {
        // Boolean / fixed-effect enchantments: higher levels have no additional effect.
        Enchantment::AquaAffinity
        | Enchantment::BindingCurse
        | Enchantment::Channeling
        | Enchantment::Flame
        | Enchantment::Infinity
        | Enchantment::Mending
        | Enchantment::Multishot
        | Enchantment::SilkTouch
        | Enchantment::VanishingCurse => 1,
        // Water movement penalty reaches 0% at level 3.
        Enchantment::DepthStrider => 3,
        // Quick Charge >= 6 breaks crossbows; Lure >= 6 breaks fishing; Swift Sneak caps at 100% speed at 5.
        Enchantment::Lure | Enchantment::QuickCharge | Enchantment::SwiftSneak => 5,
        // Breach reaches 100% armor bypass at 7; Feather Falling reaches the 20 EPF cap at 7.
        Enchantment::Breach | Enchantment::FeatherFalling => 7,
        // Specialized protections reach the 20 EPF cap at 10.
        Enchantment::BlastProtection
        | Enchantment::FireProtection
        | Enchantment::ProjectileProtection => 10,
        // Frost Walker radius `min(16, 2 + level)` caps at level 14.
        Enchantment::FrostWalker => 14,
        // Protection reaches the 20 EPF cap at 20.
        Enchantment::Protection => 20,
        // Luck of the Sea reaches 100% treasure weight at 85.
        Enchantment::LuckOfTheSea => 85,
        // Trident loyalty is synced as a signed byte; >= 128 overflows and breaks return.
        Enchantment::Loyalty => 127,
        // Scaling enchantments work up to the vanilla 255 data-component limit.
        Enchantment::BaneOfArthropods
        | Enchantment::Density
        | Enchantment::Efficiency
        | Enchantment::FireAspect
        | Enchantment::Fortune
        | Enchantment::Impaling
        | Enchantment::Knockback
        | Enchantment::Looting
        | Enchantment::Lunge
        | Enchantment::Piercing
        | Enchantment::Power
        | Enchantment::Punch
        | Enchantment::Respiration
        | Enchantment::Riptide
        | Enchantment::Sharpness
        | Enchantment::Smite
        | Enchantment::SoulSpeed
        | Enchantment::SweepingEdge
        | Enchantment::Thorns
        | Enchantment::Unbreaking
        | Enchantment::WindBurst => VANILLA_COMPONENT_MAX_LEVEL,
    }
}

/// Selects a random enchantment below its vanilla max level to upgrade by 1 when forging is
/// at least level 100 and `roll` (a uniform value in `[0, 1)`) falls under the 1% chance.
pub(crate) fn select_enchantment_upgrade(
    enchantments: &[EnchantmentValue],
    level: u32,
    roll: f64,
    pick_index: impl FnOnce(usize) -> usize,
) -> Option<(Enchantment, u32)> {
    if level < ENCHANT_UPGRADE_MIN_LEVEL || roll >= ENCHANT_UPGRADE_CHANCE {
        return None;
    }
    let candidates: Vec<_> = enchantments
        .iter()
        .filter(|entry| entry.level < vanilla_max_enchantment_level(entry.enchantment))
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let chosen = candidates.get(pick_index(candidates.len()))?;
    Some((chosen.enchantment, chosen.level + 1))
}

/// Gives a repaired item a 1% chance at forging level 100+ to raise one random enchantment by 1,
/// capped at the vanilla maximum level.
pub(crate) async fn try_upgrade_random_enchantment(stack: &ItemStack, level: u32) {
    if level < ENCHANT_UPGRADE_MIN_LEVEL {
        return;
    }
    let roll = fastrand::f64();
    if roll >= ENCHANT_UPGRADE_CHANCE {
        return;
    }
    let enchantments = stack.get_enchantments().await;
    let Some((enchantment, new_level)) =
        select_enchantment_upgrade(&enchantments, level, roll, |len| fastrand::usize(..len))
    else {
        return;
    };
    stack.add_enchantment(enchantment, new_level).await;
}

async fn read_durability_components(stack: &ItemStack) -> Option<(i32, Option<i32>)> {
    let mut damage = 0;
    let mut max_damage = None;
    for component in stack.get_components().await {
        match component.component {
            DataComponent::Damage => damage = decode_varint(&component.value)?,
            DataComponent::MaxDamage => max_damage = Some(decode_varint(&component.value)?),
            _ => {}
        }
    }
    Some((damage, max_damage))
}

fn decode_varint(bytes: &[u8]) -> Option<i32> {
    let mut value = 0u32;
    for (index, &byte) in bytes.iter().enumerate() {
        if index == 4 && byte > 0x07 {
            return None;
        }
        value |= u32::from(byte & 0x7f) << (index * 7);
        if byte & 0x80 == 0 {
            return (index + 1 == bytes.len()).then_some(value as i32);
        }
    }
    None
}

fn encode_varint(mut value: i32) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(5);
    while value >= 0x80 {
        bytes.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_all_vanilla_pickaxes_axes_and_swords() {
        let tiers = [
            (
                [
                    "minecraft:wooden_pickaxe",
                    "minecraft:wooden_axe",
                    "minecraft:wooden_sword",
                ],
                59,
                RepairMaterial::Planks,
                "minecraft:oak_planks",
            ),
            (
                [
                    "minecraft:stone_pickaxe",
                    "minecraft:stone_axe",
                    "minecraft:stone_sword",
                ],
                131,
                RepairMaterial::Stone,
                "minecraft:cobblestone",
            ),
            (
                [
                    "minecraft:copper_pickaxe",
                    "minecraft:copper_axe",
                    "minecraft:copper_sword",
                ],
                190,
                RepairMaterial::CopperIngot,
                "minecraft:copper_ingot",
            ),
            (
                [
                    "minecraft:iron_pickaxe",
                    "minecraft:iron_axe",
                    "minecraft:iron_sword",
                ],
                250,
                RepairMaterial::IronIngot,
                "minecraft:iron_ingot",
            ),
            (
                [
                    "minecraft:golden_pickaxe",
                    "minecraft:golden_axe",
                    "minecraft:golden_sword",
                ],
                32,
                RepairMaterial::GoldIngot,
                "minecraft:gold_ingot",
            ),
            (
                [
                    "minecraft:diamond_pickaxe",
                    "minecraft:diamond_axe",
                    "minecraft:diamond_sword",
                ],
                1561,
                RepairMaterial::Diamond,
                "minecraft:diamond",
            ),
            (
                [
                    "minecraft:netherite_pickaxe",
                    "minecraft:netherite_axe",
                    "minecraft:netherite_sword",
                ],
                2031,
                RepairMaterial::NetheriteIngot,
                "minecraft:netherite_ingot",
            ),
        ];

        for (tools, max_damage, material, sample_item) in tiers {
            assert!(material.matches(sample_item));
            for tool in tools {
                assert_eq!(
                    tool_spec(tool),
                    Some(ToolSpec {
                        max_damage,
                        material,
                    })
                );
            }
        }
        assert_eq!(tool_spec("minecraft:iron_shovel"), None);
        assert_eq!(tool_spec("minecraft:iron_chestplate"), None);
        assert_eq!(tool_spec("custom:diamond_pickaxe"), None);
        assert!(!RepairMaterial::Diamond.matches("custom:diamond"));
    }

    #[test]
    fn repair_experience_scales_restored_durability() {
        assert_eq!(repair_experience(RepairMaterial::IronIngot, 0), 0);
        assert_eq!(repair_experience(RepairMaterial::IronIngot, -5), 0);
        assert_eq!(repair_experience(RepairMaterial::GoldIngot, 10), 3);
        assert_eq!(repair_experience(RepairMaterial::Planks, 10), 6);
        assert_eq!(repair_experience(RepairMaterial::Stone, 10), 13);
        assert_eq!(repair_experience(RepairMaterial::CopperIngot, 10), 20);
        assert_eq!(repair_experience(RepairMaterial::IronIngot, 62), 155);
        assert_eq!(repair_experience(RepairMaterial::Diamond, 100), 500);
        assert_eq!(repair_experience(RepairMaterial::NetheriteIngot, 100), 600);
    }

    #[test]
    fn double_repair_chance_starts_at_level_40_and_caps_at_100() {
        assert_eq!(double_repair_chance(39), 0.0);
        assert!((double_repair_chance(40) - 0.4).abs() < 1e-9);
        assert!((double_repair_chance(70) - 0.7).abs() < 1e-9);
        assert!((double_repair_chance(100) - 1.0).abs() < 1e-9);
        assert!((double_repair_chance(500) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn double_repair_applies_only_when_roll_is_under_chance() {
        let single = calculate_repair(1561, 1500, 1, 40, 0.4).unwrap();
        let doubled = calculate_repair(1561, 1500, 1, 40, 0.39).unwrap();
        assert_eq!(doubled.restored, single.restored * 2);
        let below = calculate_repair(1561, 1500, 1, 39, 0.0).unwrap();
        assert!(below.restored < doubled.restored);
    }

    #[test]
    fn repair_bonus_scales_linearly_to_level_cap() {
        assert!((repair_bonus(0) - 0.001).abs() < 1e-9);
        assert!((repair_bonus(1) - 0.001).abs() < 1e-9);
        assert!((repair_bonus(50) - (0.001 + 1.999 * 49.0 / 99.0)).abs() < 1e-9);
        assert!((repair_bonus(100) - 2.0).abs() < 1e-9);
        assert!((repair_bonus(500) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn level_bonus_increases_durability_per_material() {
        assert_eq!(
            calculate_repair(1561, 1500, 1, 100, 1.0),
            Some(RepairPlan {
                consumed: 1,
                new_damage: 330,
                restored: 1170,
            })
        );
        assert_eq!(
            calculate_repair(250, 200, 5, 100, 1.0),
            Some(RepairPlan {
                consumed: 2,
                new_damage: 0,
                restored: 200,
            })
        );
    }

    #[test]
    fn repairs_quarter_of_max_durability_per_material() {
        assert_eq!(calculate_repair(250, 0, 1, 1, 1.0), None);
        assert_eq!(calculate_repair(250, 100, 0, 1, 1.0), None);
        assert_eq!(
            calculate_repair(250, 100, 1, 1, 1.0),
            Some(RepairPlan {
                consumed: 1,
                new_damage: 38,
                restored: 62,
            })
        );
        assert_eq!(
            calculate_repair(250, 100, 5, 1, 1.0),
            Some(RepairPlan {
                consumed: 2,
                new_damage: 0,
                restored: 100,
            })
        );
        assert_eq!(
            calculate_repair(1561, 500, 3, 1, 1.0),
            Some(RepairPlan {
                consumed: 2,
                new_damage: 0,
                restored: 500,
            })
        );
        assert_eq!(
            calculate_repair(32, 31, 4, 1, 1.0),
            Some(RepairPlan {
                consumed: 4,
                new_damage: 0,
                restored: 31,
            })
        );
    }

    #[test]
    fn enchantment_upgrade_requires_level_100_and_roll_under_one_percent() {
        let enchants = [EnchantmentValue {
            enchantment: Enchantment::Efficiency,
            level: 3,
        }];
        assert_eq!(select_enchantment_upgrade(&enchants, 99, 0.0, |_| 0), None);
        assert_eq!(
            select_enchantment_upgrade(&enchants, 100, 0.01, |_| 0),
            None
        );
        assert_eq!(
            select_enchantment_upgrade(&enchants, 100, 0.0099, |_| 0),
            Some((Enchantment::Efficiency, 4))
        );
        assert_eq!(
            select_enchantment_upgrade(&enchants, 150, 0.0, |_| 0),
            Some((Enchantment::Efficiency, 4))
        );
    }

    #[test]
    fn enchantment_upgrade_skips_maxed_and_picks_among_upgradeable() {
        let enchants = [
            EnchantmentValue {
                enchantment: Enchantment::Mending,
                level: 1,
            },
            EnchantmentValue {
                enchantment: Enchantment::Efficiency,
                level: 255,
            },
            EnchantmentValue {
                enchantment: Enchantment::Unbreaking,
                level: 3,
            },
            EnchantmentValue {
                enchantment: Enchantment::Fortune,
                level: 5,
            },
            EnchantmentValue {
                enchantment: Enchantment::Sharpness,
                level: 300,
            },
        ];
        assert_eq!(
            select_enchantment_upgrade(&enchants, 100, 0.0, |len| {
                assert_eq!(len, 2);
                0
            }),
            Some((Enchantment::Unbreaking, 4))
        );
        assert_eq!(
            select_enchantment_upgrade(&enchants, 100, 0.0, |len| {
                assert_eq!(len, 2);
                1
            }),
            Some((Enchantment::Fortune, 6))
        );
    }

    #[test]
    fn enchantment_upgrade_returns_none_when_empty_or_all_at_cap() {
        assert_eq!(select_enchantment_upgrade(&[], 100, 0.0, |_| 0), None);
        let maxed = [
            EnchantmentValue {
                enchantment: Enchantment::Mending,
                level: 1,
            },
            EnchantmentValue {
                enchantment: Enchantment::Efficiency,
                level: 255,
            },
            EnchantmentValue {
                enchantment: Enchantment::QuickCharge,
                level: 5,
            },
        ];
        assert_eq!(select_enchantment_upgrade(&maxed, 100, 0.0, |_| 0), None);
    }

    #[test]
    fn vanilla_max_levels_reflect_effective_and_component_limits() {
        assert_eq!(vanilla_max_enchantment_level(Enchantment::Mending), 1);
        assert_eq!(vanilla_max_enchantment_level(Enchantment::SilkTouch), 1);
        assert_eq!(vanilla_max_enchantment_level(Enchantment::DepthStrider), 3);
        assert_eq!(vanilla_max_enchantment_level(Enchantment::QuickCharge), 5);
        assert_eq!(vanilla_max_enchantment_level(Enchantment::Lure), 5);
        assert_eq!(vanilla_max_enchantment_level(Enchantment::SwiftSneak), 5);
        assert_eq!(vanilla_max_enchantment_level(Enchantment::Breach), 7);
        assert_eq!(vanilla_max_enchantment_level(Enchantment::Protection), 20);
        assert_eq!(vanilla_max_enchantment_level(Enchantment::Loyalty), 127);
        assert_eq!(vanilla_max_enchantment_level(Enchantment::Fortune), 255);
        assert_eq!(vanilla_max_enchantment_level(Enchantment::Efficiency), 255);
        assert_eq!(vanilla_max_enchantment_level(Enchantment::Unbreaking), 255);
        assert_eq!(vanilla_max_enchantment_level(Enchantment::Sharpness), 255);
        assert_eq!(vanilla_max_enchantment_level(Enchantment::Looting), 255);
    }
}
