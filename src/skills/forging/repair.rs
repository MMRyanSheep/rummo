use pumpkin_plugin_api::wit::pumpkin::plugin::data_components::DataComponent;
use pumpkin_plugin_api::{Item, ItemStack, ItemStackExt};

const REPAIR_DIVISOR: i32 = 4;
const MAX_BONUS_LEVEL: u32 = 1000;
const MIN_REPAIR_BONUS: f64 = 0.001;
const MAX_REPAIR_BONUS: f64 = 2.0;
const DOUBLE_REPAIR_MIN_LEVEL: u32 = 400;
const DOUBLE_REPAIR_MIN_CHANCE: f64 = 0.4;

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

    pub(crate) fn matches(self, item: Item) -> bool {
        match self {
            Self::Planks => matches!(
                item,
                Item::OakPlanks
                    | Item::SprucePlanks
                    | Item::BirchPlanks
                    | Item::JunglePlanks
                    | Item::AcaciaPlanks
                    | Item::DarkOakPlanks
                    | Item::MangrovePlanks
                    | Item::CherryPlanks
                    | Item::PaleOakPlanks
                    | Item::PoplarPlanks
                    | Item::BambooPlanks
                    | Item::CrimsonPlanks
                    | Item::WarpedPlanks
            ),
            Self::Stone => matches!(
                item,
                Item::Cobblestone | Item::CobbledDeepslate | Item::Blackstone
            ),
            Self::CopperIngot => item == Item::CopperIngot,
            Self::IronIngot => item == Item::IronIngot,
            Self::GoldIngot => item == Item::GoldIngot,
            Self::Diamond => item == Item::Diamond,
            Self::NetheriteIngot => item == Item::NetheriteIngot,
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
pub(crate) fn tool_spec(item: Item) -> Option<ToolSpec> {
    let (max_damage, material) = match item {
        Item::WoodenPickaxe | Item::WoodenAxe | Item::WoodenSword => (59, RepairMaterial::Planks),
        Item::StonePickaxe | Item::StoneAxe | Item::StoneSword => (131, RepairMaterial::Stone),
        Item::CopperPickaxe | Item::CopperAxe | Item::CopperSword => {
            (190, RepairMaterial::CopperIngot)
        }
        Item::IronPickaxe | Item::IronAxe | Item::IronSword => (250, RepairMaterial::IronIngot),
        Item::GoldenPickaxe | Item::GoldenAxe | Item::GoldenSword => {
            (32, RepairMaterial::GoldIngot)
        }
        Item::DiamondPickaxe | Item::DiamondAxe | Item::DiamondSword => {
            (1561, RepairMaterial::Diamond)
        }
        Item::NetheritePickaxe | Item::NetheriteAxe | Item::NetheriteSword => {
            (2031, RepairMaterial::NetheriteIngot)
        }
        _ => return None,
    };
    Some(ToolSpec {
        max_damage,
        material,
    })
}

/// Forging repair bonus, rising linearly from +0.1% at level 1 to +200% at level 1000.
fn repair_bonus(level: u32) -> f64 {
    let level = level.clamp(1, MAX_BONUS_LEVEL);
    MIN_REPAIR_BONUS
        + (MAX_REPAIR_BONUS - MIN_REPAIR_BONUS) * f64::from(level - 1)
            / f64::from(MAX_BONUS_LEVEL - 1)
}

/// Chance to double the restored durability: 0 below level 400, then 40% rising linearly to 100% at level 1000.
fn double_repair_chance(level: u32) -> f64 {
    if level < DOUBLE_REPAIR_MIN_LEVEL {
        return 0.0;
    }
    let level = level.min(MAX_BONUS_LEVEL);
    DOUBLE_REPAIR_MIN_CHANCE
        + (1.0 - DOUBLE_REPAIR_MIN_CHANCE) * f64::from(level - DOUBLE_REPAIR_MIN_LEVEL)
            / f64::from(MAX_BONUS_LEVEL - DOUBLE_REPAIR_MIN_LEVEL)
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

/// Plans a tool-plus-material repair for the two forging input stacks.
pub(crate) fn plan_repair(first: &ItemStack, second: &ItemStack, level: u32) -> Option<RepairPlan> {
    if first.get_count() != 1 {
        return None;
    }
    let spec = first.get_item().and_then(tool_spec)?;
    let second_item = second.get_item()?;
    if !spec.material.matches(second_item) {
        return None;
    }
    let (damage, max_damage_override) = read_durability_components(first)?;
    let max_damage = max_damage_override.unwrap_or(spec.max_damage);
    calculate_repair(
        max_damage,
        damage,
        second.get_count(),
        level,
        fastrand::f64(),
    )
}

/// Clones `original` with all non-damage components preserved and `new_damage` applied.
pub(crate) fn build_repaired_stack(original: &ItemStack, new_damage: i32) -> ItemStack {
    let registry_key = original.get_registry_key();
    let components = original.get_components();
    let repaired = ItemStack::new(&registry_key, 1);
    for component in &components {
        if component.component == DataComponent::Damage {
            continue;
        }
        repaired.set_component(component.component, &component.value);
    }
    if new_damage > 0 {
        repaired.set_component(DataComponent::Damage, &encode_varint(new_damage));
    }
    repaired
}

fn read_durability_components(stack: &ItemStack) -> Option<(i32, Option<i32>)> {
    let mut damage = 0;
    let mut max_damage = None;
    for component in stack.get_components() {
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
    let mut bytes = Vec::new();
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
                [Item::WoodenPickaxe, Item::WoodenAxe, Item::WoodenSword],
                59,
                RepairMaterial::Planks,
                Item::OakPlanks,
            ),
            (
                [Item::StonePickaxe, Item::StoneAxe, Item::StoneSword],
                131,
                RepairMaterial::Stone,
                Item::Cobblestone,
            ),
            (
                [Item::CopperPickaxe, Item::CopperAxe, Item::CopperSword],
                190,
                RepairMaterial::CopperIngot,
                Item::CopperIngot,
            ),
            (
                [Item::IronPickaxe, Item::IronAxe, Item::IronSword],
                250,
                RepairMaterial::IronIngot,
                Item::IronIngot,
            ),
            (
                [Item::GoldenPickaxe, Item::GoldenAxe, Item::GoldenSword],
                32,
                RepairMaterial::GoldIngot,
                Item::GoldIngot,
            ),
            (
                [Item::DiamondPickaxe, Item::DiamondAxe, Item::DiamondSword],
                1561,
                RepairMaterial::Diamond,
                Item::Diamond,
            ),
            (
                [
                    Item::NetheritePickaxe,
                    Item::NetheriteAxe,
                    Item::NetheriteSword,
                ],
                2031,
                RepairMaterial::NetheriteIngot,
                Item::NetheriteIngot,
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
        assert_eq!(tool_spec(Item::IronShovel), None);
        assert_eq!(tool_spec(Item::IronChestplate), None);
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
    fn double_repair_chance_starts_at_level_400_and_caps_at_1000() {
        assert_eq!(double_repair_chance(399), 0.0);
        assert!((double_repair_chance(400) - 0.4).abs() < 1e-9);
        assert!((double_repair_chance(700) - 0.7).abs() < 1e-9);
        assert!((double_repair_chance(1000) - 1.0).abs() < 1e-9);
        assert!((double_repair_chance(5000) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn double_repair_applies_only_when_roll_is_under_chance() {
        let single = calculate_repair(1561, 1500, 1, 400, 0.4).unwrap();
        let doubled = calculate_repair(1561, 1500, 1, 400, 0.39).unwrap();
        assert_eq!(doubled.restored, single.restored * 2);
        let below = calculate_repair(1561, 1500, 1, 399, 0.0).unwrap();
        assert!(below.restored < doubled.restored);
    }

    #[test]
    fn repair_bonus_scales_linearly_to_level_cap() {
        assert!((repair_bonus(0) - 0.001).abs() < 1e-9);
        assert!((repair_bonus(1) - 0.001).abs() < 1e-9);
        assert!((repair_bonus(500) - (0.001 + 1.999 * 499.0 / 999.0)).abs() < 1e-9);
        assert!((repair_bonus(1000) - 2.0).abs() < 1e-9);
        assert!((repair_bonus(5000) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn level_bonus_increases_durability_per_material() {
        assert_eq!(
            calculate_repair(1561, 1500, 1, 1000, 1.0),
            Some(RepairPlan {
                consumed: 1,
                new_damage: 330,
                restored: 1170,
            })
        );
        assert_eq!(
            calculate_repair(250, 200, 5, 1000, 1.0),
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
}
