use pumpkin_plugin_api::common::{NbtEntry, NbtTag, NbtTree};

use crate::keys::RegistryKey;

/// Container item types that participate in vanilla potion brewing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PotionContainer {
    Potion,
    SplashPotion,
    LingeringPotion,
}

impl PotionContainer {
    pub(crate) fn from_item_key<'a>(item_key: impl Into<RegistryKey<'a>>) -> Option<Self> {
        match item_key.into().vanilla()? {
            "potion" => Some(Self::Potion),
            "splash_potion" => Some(Self::SplashPotion),
            "lingering_potion" => Some(Self::LingeringPotion),
            _ => None,
        }
    }

    const fn tier(self) -> u8 {
        match self {
            Self::Potion => 0,
            Self::SplashPotion => 1,
            Self::LingeringPotion => 2,
        }
    }
}

/// Brewing progression stage used to select Alchemy experience.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PotionStage {
    One,
    Two,
    Three,
    Four,
}

/// Vanilla potion variants matching Pumpkin's `Potion` registry IDs (`0..=47`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PotionKind {
    Water,
    Mundane,
    Thick,
    Awkward,
    NightVision,
    LongNightVision,
    Invisibility,
    LongInvisibility,
    Leaping,
    LongLeaping,
    StrongLeaping,
    FireResistance,
    LongFireResistance,
    Swiftness,
    LongSwiftness,
    StrongSwiftness,
    Slowness,
    LongSlowness,
    StrongSlowness,
    TurtleMaster,
    LongTurtleMaster,
    StrongTurtleMaster,
    WaterBreathing,
    LongWaterBreathing,
    Healing,
    StrongHealing,
    Harming,
    StrongHarming,
    Poison,
    LongPoison,
    StrongPoison,
    Regeneration,
    LongRegeneration,
    StrongRegeneration,
    Strength,
    LongStrength,
    StrongStrength,
    Weakness,
    LongWeakness,
    Luck,
    SlowFalling,
    LongSlowFalling,
    WindCharged,
    Weaving,
    Oozing,
    Infested,
    Freezing,
    LongFreezing,
}

impl PotionKind {
    pub(crate) const fn from_id(id: i32) -> Option<Self> {
        match id {
            0 => Some(Self::Water),
            1 => Some(Self::Mundane),
            2 => Some(Self::Thick),
            3 => Some(Self::Awkward),
            4 => Some(Self::NightVision),
            5 => Some(Self::LongNightVision),
            6 => Some(Self::Invisibility),
            7 => Some(Self::LongInvisibility),
            8 => Some(Self::Leaping),
            9 => Some(Self::LongLeaping),
            10 => Some(Self::StrongLeaping),
            11 => Some(Self::FireResistance),
            12 => Some(Self::LongFireResistance),
            13 => Some(Self::Swiftness),
            14 => Some(Self::LongSwiftness),
            15 => Some(Self::StrongSwiftness),
            16 => Some(Self::Slowness),
            17 => Some(Self::LongSlowness),
            18 => Some(Self::StrongSlowness),
            19 => Some(Self::TurtleMaster),
            20 => Some(Self::LongTurtleMaster),
            21 => Some(Self::StrongTurtleMaster),
            22 => Some(Self::WaterBreathing),
            23 => Some(Self::LongWaterBreathing),
            24 => Some(Self::Healing),
            25 => Some(Self::StrongHealing),
            26 => Some(Self::Harming),
            27 => Some(Self::StrongHarming),
            28 => Some(Self::Poison),
            29 => Some(Self::LongPoison),
            30 => Some(Self::StrongPoison),
            31 => Some(Self::Regeneration),
            32 => Some(Self::LongRegeneration),
            33 => Some(Self::StrongRegeneration),
            34 => Some(Self::Strength),
            35 => Some(Self::LongStrength),
            36 => Some(Self::StrongStrength),
            37 => Some(Self::Weakness),
            38 => Some(Self::LongWeakness),
            39 => Some(Self::Luck),
            40 => Some(Self::SlowFalling),
            41 => Some(Self::LongSlowFalling),
            42 => Some(Self::WindCharged),
            43 => Some(Self::Weaving),
            44 => Some(Self::Oozing),
            45 => Some(Self::Infested),
            46 => Some(Self::Freezing),
            47 => Some(Self::LongFreezing),
            _ => None,
        }
    }

    pub(crate) fn from_name<'a>(name: impl Into<RegistryKey<'a>>) -> Option<Self> {
        match name.into().vanilla()? {
            "water" => Some(Self::Water),
            "mundane" => Some(Self::Mundane),
            "thick" => Some(Self::Thick),
            "awkward" => Some(Self::Awkward),
            "night_vision" => Some(Self::NightVision),
            "long_night_vision" => Some(Self::LongNightVision),
            "invisibility" => Some(Self::Invisibility),
            "long_invisibility" => Some(Self::LongInvisibility),
            "leaping" => Some(Self::Leaping),
            "long_leaping" => Some(Self::LongLeaping),
            "strong_leaping" => Some(Self::StrongLeaping),
            "fire_resistance" => Some(Self::FireResistance),
            "long_fire_resistance" => Some(Self::LongFireResistance),
            "swiftness" => Some(Self::Swiftness),
            "long_swiftness" => Some(Self::LongSwiftness),
            "strong_swiftness" => Some(Self::StrongSwiftness),
            "slowness" => Some(Self::Slowness),
            "long_slowness" => Some(Self::LongSlowness),
            "strong_slowness" => Some(Self::StrongSlowness),
            "turtle_master" => Some(Self::TurtleMaster),
            "long_turtle_master" => Some(Self::LongTurtleMaster),
            "strong_turtle_master" => Some(Self::StrongTurtleMaster),
            "water_breathing" => Some(Self::WaterBreathing),
            "long_water_breathing" => Some(Self::LongWaterBreathing),
            "healing" => Some(Self::Healing),
            "strong_healing" => Some(Self::StrongHealing),
            "harming" => Some(Self::Harming),
            "strong_harming" => Some(Self::StrongHarming),
            "poison" => Some(Self::Poison),
            "long_poison" => Some(Self::LongPoison),
            "strong_poison" => Some(Self::StrongPoison),
            "regeneration" => Some(Self::Regeneration),
            "long_regeneration" => Some(Self::LongRegeneration),
            "strong_regeneration" => Some(Self::StrongRegeneration),
            "strength" => Some(Self::Strength),
            "long_strength" => Some(Self::LongStrength),
            "strong_strength" => Some(Self::StrongStrength),
            "weakness" => Some(Self::Weakness),
            "long_weakness" => Some(Self::LongWeakness),
            "luck" => Some(Self::Luck),
            "slow_falling" => Some(Self::SlowFalling),
            "long_slow_falling" => Some(Self::LongSlowFalling),
            "wind_charged" => Some(Self::WindCharged),
            "weaving" => Some(Self::Weaving),
            "oozing" => Some(Self::Oozing),
            "infested" => Some(Self::Infested),
            "freezing" => Some(Self::Freezing),
            "long_freezing" => Some(Self::LongFreezing),
            _ => None,
        }
    }

    const fn base_tier(self) -> u8 {
        match self {
            Self::Water => 0,
            Self::Mundane | Self::Thick | Self::Awkward => 1,
            Self::NightVision
            | Self::Invisibility
            | Self::Leaping
            | Self::FireResistance
            | Self::Swiftness
            | Self::Slowness
            | Self::TurtleMaster
            | Self::WaterBreathing
            | Self::Healing
            | Self::Harming
            | Self::Poison
            | Self::Regeneration
            | Self::Strength
            | Self::Weakness
            | Self::Luck
            | Self::SlowFalling
            | Self::WindCharged
            | Self::Weaving
            | Self::Oozing
            | Self::Infested
            | Self::Freezing => 2,
            Self::LongNightVision
            | Self::LongInvisibility
            | Self::LongLeaping
            | Self::StrongLeaping
            | Self::LongFireResistance
            | Self::LongSwiftness
            | Self::StrongSwiftness
            | Self::LongSlowness
            | Self::StrongSlowness
            | Self::LongTurtleMaster
            | Self::StrongTurtleMaster
            | Self::LongWaterBreathing
            | Self::StrongHealing
            | Self::StrongHarming
            | Self::LongPoison
            | Self::StrongPoison
            | Self::LongRegeneration
            | Self::StrongRegeneration
            | Self::LongStrength
            | Self::StrongStrength
            | Self::LongWeakness
            | Self::LongSlowFalling
            | Self::LongFreezing => 3,
        }
    }
}

/// Returns the static canonical vanilla ingredient name if `item_id` is a valid brewing ingredient.
pub(crate) fn canonical_vanilla_ingredient<'a>(
    item_id: impl Into<RegistryKey<'a>>,
) -> Option<&'static str> {
    match item_id.into().vanilla()? {
        "blaze_powder" => Some("blaze_powder"),
        "breeze_rod" => Some("breeze_rod"),
        "cobweb" => Some("cobweb"),
        "dragon_breath" => Some("dragon_breath"),
        "fermented_spider_eye" => Some("fermented_spider_eye"),
        "ghast_tear" => Some("ghast_tear"),
        "glistering_melon_slice" => Some("glistering_melon_slice"),
        "glowstone_dust" => Some("glowstone_dust"),
        "golden_carrot" => Some("golden_carrot"),
        "gunpowder" => Some("gunpowder"),
        "ice_ball" => Some("ice_ball"),
        "magma_cream" => Some("magma_cream"),
        "nether_wart" => Some("nether_wart"),
        "phantom_membrane" => Some("phantom_membrane"),
        "pufferfish" => Some("pufferfish"),
        "rabbit_foot" => Some("rabbit_foot"),
        "redstone" => Some("redstone"),
        "slime_block" => Some("slime_block"),
        "spider_eye" => Some("spider_eye"),
        "stone" => Some("stone"),
        "sugar" => Some("sugar"),
        "turtle_helmet" => Some("turtle_helmet"),
        _ => None,
    }
}

/// Returns the Alchemy experience stage if `(container, potion, ingredient_id)` matches a vanilla recipe.
pub(crate) fn brew_stage<'a>(
    container: PotionContainer,
    potion: PotionKind,
    ingredient_id: impl Into<RegistryKey<'a>>,
) -> Option<PotionStage> {
    let ingredient_id = ingredient_id.into().vanilla()?;
    if !is_vanilla_brew(container, potion, ingredient_id) {
        return None;
    }
    let stage = match potion.base_tier() + container.tier() + 1 {
        1 => PotionStage::One,
        2 => PotionStage::Two,
        3 => PotionStage::Three,
        _ => PotionStage::Four,
    };
    Some(stage)
}

fn is_vanilla_brew(container: PotionContainer, potion: PotionKind, ingredient_id: &str) -> bool {
    if potion == PotionKind::Luck {
        return false;
    }
    match (container, ingredient_id) {
        (PotionContainer::Potion, "gunpowder")
        | (PotionContainer::SplashPotion, "dragon_breath") => return true,
        _ => {}
    }
    match potion {
        PotionKind::Water => matches!(
            ingredient_id,
            "nether_wart"
                | "glowstone_dust"
                | "fermented_spider_eye"
                | "blaze_powder"
                | "breeze_rod"
                | "cobweb"
                | "ghast_tear"
                | "glistering_melon_slice"
                | "ice_ball"
                | "magma_cream"
                | "rabbit_foot"
                | "redstone"
                | "slime_block"
                | "spider_eye"
                | "stone"
                | "sugar"
        ),
        PotionKind::Awkward => matches!(
            ingredient_id,
            "blaze_powder"
                | "breeze_rod"
                | "cobweb"
                | "ghast_tear"
                | "glistering_melon_slice"
                | "golden_carrot"
                | "ice_ball"
                | "magma_cream"
                | "phantom_membrane"
                | "pufferfish"
                | "rabbit_foot"
                | "slime_block"
                | "spider_eye"
                | "stone"
                | "sugar"
                | "turtle_helmet"
        ),
        PotionKind::FireResistance
        | PotionKind::Freezing
        | PotionKind::Invisibility
        | PotionKind::SlowFalling
        | PotionKind::WaterBreathing
        | PotionKind::Weakness => ingredient_id == "redstone",
        PotionKind::Harming => ingredient_id == "glowstone_dust",
        PotionKind::Healing => matches!(ingredient_id, "glowstone_dust" | "fermented_spider_eye"),
        PotionKind::NightVision => matches!(ingredient_id, "redstone" | "fermented_spider_eye"),
        PotionKind::Leaping | PotionKind::Poison | PotionKind::Swiftness => {
            matches!(
                ingredient_id,
                "redstone" | "glowstone_dust" | "fermented_spider_eye"
            )
        }
        PotionKind::Regeneration
        | PotionKind::Slowness
        | PotionKind::Strength
        | PotionKind::TurtleMaster => matches!(ingredient_id, "redstone" | "glowstone_dust"),
        PotionKind::LongLeaping
        | PotionKind::LongNightVision
        | PotionKind::LongPoison
        | PotionKind::LongSwiftness
        | PotionKind::StrongHealing
        | PotionKind::StrongPoison => ingredient_id == "fermented_spider_eye",
        _ => false,
    }
}

/// Extracts the vanilla potion variant from an `ItemStack::to_nbt` tree.
pub(crate) fn potion_from_nbt(tree: &NbtTree) -> Option<PotionKind> {
    let root_entries = compound_entries(tree, tree.root)?;
    let components_idx = find_entry(root_entries, "components")?;
    let components_entries = compound_entries(tree, components_idx)?;
    let contents_idx = find_entry(components_entries, "minecraft:potion_contents")
        .or_else(|| find_entry(components_entries, "potion_contents"))?;
    let contents_entries = compound_entries(tree, contents_idx)?;
    let potion_idx = find_entry(contents_entries, "potion")?;
    match tree.tags.get(potion_idx as usize)? {
        NbtTag::Int(id) => PotionKind::from_id(*id),
        NbtTag::StringTag(name) => PotionKind::from_name(name),
        _ => None,
    }
}

fn compound_entries(tree: &NbtTree, index: u32) -> Option<&[NbtEntry]> {
    match tree.tags.get(index as usize)? {
        NbtTag::Compound(entries) => Some(entries),
        _ => None,
    }
}

fn find_entry(entries: &[NbtEntry], key: &str) -> Option<u32> {
    entries
        .iter()
        .find_map(|entry| (entry.key == key).then_some(entry.value))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_CONTAINERS: [PotionContainer; 3] = [
        PotionContainer::Potion,
        PotionContainer::SplashPotion,
        PotionContainer::LingeringPotion,
    ];

    const ALL_INGREDIENTS: [&str; 22] = [
        "blaze_powder",
        "breeze_rod",
        "cobweb",
        "dragon_breath",
        "fermented_spider_eye",
        "ghast_tear",
        "glistering_melon_slice",
        "glowstone_dust",
        "golden_carrot",
        "gunpowder",
        "ice_ball",
        "magma_cream",
        "nether_wart",
        "phantom_membrane",
        "pufferfish",
        "rabbit_foot",
        "redstone",
        "slime_block",
        "spider_eye",
        "stone",
        "sugar",
        "turtle_helmet",
    ];

    #[test]
    fn matches_exact_vanilla_brewing_recipe_count() {
        let mut count = 0usize;
        for container in ALL_CONTAINERS {
            for id in 0..=47 {
                let potion = PotionKind::from_id(id).unwrap();
                for ingredient in ALL_INGREDIENTS {
                    assert!(canonical_vanilla_ingredient(ingredient).is_some());
                    if brew_stage(container, potion, ingredient).is_some() {
                        count += 1;
                    }
                }
            }
        }
        assert_eq!(count, 292);
    }

    #[test]
    fn classifies_stages_across_brewing_chains() {
        // Stage 1: base potions and splash water from water bottles.
        assert_eq!(
            brew_stage(PotionContainer::Potion, PotionKind::Water, "nether_wart"),
            Some(PotionStage::One)
        );
        assert_eq!(
            brew_stage(PotionContainer::Potion, PotionKind::Water, "sugar"),
            Some(PotionStage::One)
        );
        assert_eq!(
            brew_stage(PotionContainer::Potion, PotionKind::Water, "glowstone_dust"),
            Some(PotionStage::One)
        );
        assert_eq!(
            brew_stage(
                PotionContainer::Potion,
                PotionKind::Water,
                "fermented_spider_eye"
            ),
            Some(PotionStage::One)
        );
        assert_eq!(
            brew_stage(PotionContainer::Potion, PotionKind::Water, "gunpowder"),
            Some(PotionStage::One)
        );

        // Stage 2: awkward + primary ingredient, splash water + dragon's breath / wart.
        assert_eq!(
            brew_stage(PotionContainer::Potion, PotionKind::Awkward, "sugar"),
            Some(PotionStage::Two)
        );
        assert_eq!(
            brew_stage(PotionContainer::Potion, PotionKind::Awkward, "ice_ball"),
            Some(PotionStage::Two)
        );
        assert_eq!(
            brew_stage(PotionContainer::Potion, PotionKind::Awkward, "gunpowder"),
            Some(PotionStage::Two)
        );
        assert_eq!(
            brew_stage(
                PotionContainer::SplashPotion,
                PotionKind::Water,
                "dragon_breath"
            ),
            Some(PotionStage::Two)
        );

        // Stage 3: first modifier or effect corruption.
        assert_eq!(
            brew_stage(PotionContainer::Potion, PotionKind::Swiftness, "redstone"),
            Some(PotionStage::Three)
        );
        assert_eq!(
            brew_stage(
                PotionContainer::Potion,
                PotionKind::Swiftness,
                "glowstone_dust"
            ),
            Some(PotionStage::Three)
        );
        assert_eq!(
            brew_stage(PotionContainer::Potion, PotionKind::Swiftness, "gunpowder"),
            Some(PotionStage::Three)
        );
        assert_eq!(
            brew_stage(
                PotionContainer::Potion,
                PotionKind::NightVision,
                "fermented_spider_eye"
            ),
            Some(PotionStage::Three)
        );

        // Stage 4: second+ modifier, corrupted modified potions, lingering upgrades.
        assert_eq!(
            brew_stage(
                PotionContainer::Potion,
                PotionKind::LongSwiftness,
                "gunpowder"
            ),
            Some(PotionStage::Four)
        );
        assert_eq!(
            brew_stage(
                PotionContainer::SplashPotion,
                PotionKind::Swiftness,
                "redstone"
            ),
            Some(PotionStage::Four)
        );
        assert_eq!(
            brew_stage(
                PotionContainer::SplashPotion,
                PotionKind::Swiftness,
                "dragon_breath"
            ),
            Some(PotionStage::Four)
        );
        assert_eq!(
            brew_stage(
                PotionContainer::Potion,
                PotionKind::LongPoison,
                "fermented_spider_eye"
            ),
            Some(PotionStage::Four)
        );
        assert_eq!(
            brew_stage(
                PotionContainer::SplashPotion,
                PotionKind::LongSwiftness,
                "dragon_breath"
            ),
            Some(PotionStage::Four)
        );
        assert_eq!(
            brew_stage(
                PotionContainer::LingeringPotion,
                PotionKind::Swiftness,
                "redstone"
            ),
            Some(PotionStage::Four)
        );
    }

    #[test]
    fn rejects_invalid_and_unbrewable_combinations() {
        assert_eq!(
            brew_stage(PotionContainer::Potion, PotionKind::Water, "golden_carrot"),
            None
        );
        assert_eq!(
            brew_stage(
                PotionContainer::Potion,
                PotionKind::Swiftness,
                "dragon_breath"
            ),
            None
        );
        assert_eq!(
            brew_stage(
                PotionContainer::SplashPotion,
                PotionKind::Swiftness,
                "gunpowder"
            ),
            None
        );
        assert_eq!(
            brew_stage(
                PotionContainer::LingeringPotion,
                PotionKind::Swiftness,
                "dragon_breath"
            ),
            None
        );
        assert_eq!(
            brew_stage(
                PotionContainer::Potion,
                PotionKind::LongSwiftness,
                "glowstone_dust"
            ),
            None
        );
        assert_eq!(
            brew_stage(PotionContainer::Potion, PotionKind::Luck, "gunpowder"),
            None
        );
        assert_eq!(canonical_vanilla_ingredient("diamond"), None);
        assert_eq!(
            canonical_vanilla_ingredient("minecraft:nether_wart"),
            Some("nether_wart")
        );
        assert_eq!(canonical_vanilla_ingredient("custom:nether_wart"), None);
        assert_eq!(
            PotionContainer::from_item_key("minecraft:glass_bottle"),
            None
        );
        assert_eq!(PotionContainer::from_item_key("custom:potion"), None);
        assert_eq!(
            PotionContainer::from_item_key("minecraft:splash_potion"),
            Some(PotionContainer::SplashPotion)
        );
    }

    #[test]
    fn parses_potion_kind_from_nbt_tree() {
        let int_tree = NbtTree {
            root: 0,
            tags: vec![
                NbtTag::Compound(vec![NbtEntry {
                    key: "components".to_owned(),
                    value: 1,
                }]),
                NbtTag::Compound(vec![NbtEntry {
                    key: "minecraft:potion_contents".to_owned(),
                    value: 2,
                }]),
                NbtTag::Compound(vec![NbtEntry {
                    key: "potion".to_owned(),
                    value: 3,
                }]),
                NbtTag::Int(13),
            ],
        };
        assert_eq!(potion_from_nbt(&int_tree), Some(PotionKind::Swiftness));

        let string_tree = NbtTree {
            root: 0,
            tags: vec![
                NbtTag::Compound(vec![NbtEntry {
                    key: "components".to_owned(),
                    value: 1,
                }]),
                NbtTag::Compound(vec![NbtEntry {
                    key: "potion_contents".to_owned(),
                    value: 2,
                }]),
                NbtTag::Compound(vec![NbtEntry {
                    key: "potion".to_owned(),
                    value: 3,
                }]),
                NbtTag::StringTag("minecraft:awkward".to_owned()),
            ],
        };
        assert_eq!(potion_from_nbt(&string_tree), Some(PotionKind::Awkward));

        let out_of_bounds = NbtTree {
            root: 99,
            tags: Vec::new(),
        };
        assert_eq!(potion_from_nbt(&out_of_bounds), None);

        let unknown_id = NbtTree {
            root: 0,
            tags: vec![
                NbtTag::Compound(vec![NbtEntry {
                    key: "components".to_owned(),
                    value: 1,
                }]),
                NbtTag::Compound(vec![NbtEntry {
                    key: "minecraft:potion_contents".to_owned(),
                    value: 2,
                }]),
                NbtTag::Compound(vec![NbtEntry {
                    key: "potion".to_owned(),
                    value: 3,
                }]),
                NbtTag::Int(999),
            ],
        };
        assert_eq!(potion_from_nbt(&unknown_id), None);
    }
}
