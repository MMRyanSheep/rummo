use pumpkin_plugin_api::Player;

pub(crate) const MIN_LEVEL: u32 = 100;
const DISARM_CHANCE: f64 = 0.33;
/// Inventory slots outside the hotbar.
const STORAGE_SLOTS: std::ops::Range<u32> = 9..36;

pub(crate) fn disarm_chance(level: u32) -> f64 {
    if level >= MIN_LEVEL {
        DISARM_CHANCE
    } else {
        0.0
    }
}

/// Rolls to move the target's main-hand item into their storage; a full storage keeps it in hand.
pub(crate) async fn try_disarm(target: &Player, level: u32) {
    if !should_disarm(level, fastrand::f64()) {
        return;
    }
    let inventory = target.get_inventory();
    let hand_slot = u32::from(inventory.get_selected_slot());
    let storage = inventory.as_inventory();
    if storage.get_item(hand_slot).is_none() {
        return;
    }
    let Some(candidate_slot) = STORAGE_SLOTS
        .into_iter()
        .find(|&slot| storage.get_item(slot).is_none())
    else {
        return;
    };
    // Remove from the pinned hotbar slot first so concurrent hotbar changes cannot duplicate the item
    // or clear a replacement stack, then place into a currently empty storage slot with rollback.
    let Some(stack) = storage.remove_item(hand_slot).await else {
        return;
    };
    let target_slot = if storage.get_item(candidate_slot).is_none() {
        Some(candidate_slot)
    } else {
        STORAGE_SLOTS
            .into_iter()
            .find(|&slot| slot != candidate_slot && storage.get_item(slot).is_none())
    };
    if let Some(slot) = target_slot {
        storage.set_item(slot, Some(stack)).await;
    } else if storage.get_item(hand_slot).is_none() {
        storage.set_item(hand_slot, Some(stack)).await;
    } else {
        inventory.give_item(stack, true).await;
    }
}

fn should_disarm(level: u32, roll: f64) -> bool {
    level >= MIN_LEVEL && roll < DISARM_CHANCE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disarms_only_from_level_100_within_the_chance() {
        assert!(!should_disarm(99, 0.0));
        assert!(should_disarm(100, 0.0));
        assert!(should_disarm(u32::MAX, 0.329));
        assert!(!should_disarm(100, 0.33));
    }
}
