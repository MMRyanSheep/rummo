/// Minimum `age` block-state property required before a crop awards Herbalism experience.
pub(crate) fn minimum_harvest_age(block_id: &str) -> Option<u8> {
    match block_id {
        "wheat" | "carrots" | "potatoes" => Some(7),
        "beetroots" | "nether_wart" => Some(3),
        "cocoa" | "sweet_berry_bush" => Some(2),
        _ => None,
    }
}

/// Reports whether a block with the given state properties is mature enough to award Herbalism XP.
pub(crate) fn is_harvestable(block_id: &str, properties: &[(String, String)]) -> bool {
    let Some(min_age) = minimum_harvest_age(block_id) else {
        return true;
    };
    properties
        .iter()
        .any(|(key, value)| key == "age" && value.parse::<u8>().is_ok_and(|age| age >= min_age))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn age_props(age: &str) -> Vec<(String, String)> {
        vec![("age".to_owned(), age.to_owned())]
    }

    #[test]
    fn requires_mature_age_for_crops_and_berries() {
        for crop in ["wheat", "carrots", "potatoes"] {
            assert_eq!(minimum_harvest_age(crop), Some(7), "{crop}");
            assert!(!is_harvestable(crop, &age_props("0")), "{crop}");
            assert!(!is_harvestable(crop, &age_props("6")), "{crop}");
            assert!(is_harvestable(crop, &age_props("7")), "{crop}");
            assert!(!is_harvestable(crop, &[]), "{crop}");
        }

        for crop in ["beetroots", "nether_wart"] {
            assert_eq!(minimum_harvest_age(crop), Some(3), "{crop}");
            assert!(!is_harvestable(crop, &age_props("2")), "{crop}");
            assert!(is_harvestable(crop, &age_props("3")), "{crop}");
        }

        assert_eq!(minimum_harvest_age("cocoa"), Some(2));
        assert!(!is_harvestable("cocoa", &age_props("1")));
        assert!(is_harvestable(
            "cocoa",
            &[
                ("facing".to_owned(), "north".to_owned()),
                ("age".to_owned(), "2".to_owned()),
            ]
        ));

        assert_eq!(minimum_harvest_age("sweet_berry_bush"), Some(2));
        assert!(!is_harvestable("sweet_berry_bush", &age_props("0")));
        assert!(!is_harvestable("sweet_berry_bush", &age_props("1")));
        assert!(is_harvestable("sweet_berry_bush", &age_props("2")));
        assert!(is_harvestable("sweet_berry_bush", &age_props("3")));
    }

    #[test]
    fn treats_non_ageable_herbalism_blocks_as_harvestable() {
        for block in [
            "torchflower",
            "sugar_cane",
            "cactus",
            "dandelion",
            "shroomlight",
            "horn_coral",
            "bee_nest",
            "kelp",
        ] {
            assert_eq!(minimum_harvest_age(block), None, "{block}");
            assert!(is_harvestable(block, &[]), "{block}");
            assert!(is_harvestable(block, &age_props("0")), "{block}");
        }
    }
}
