use pumpkin_plugin_api::Player;
use pumpkin_plugin_api::inventory::{InventoryTransfer, TransactionError};

pub(crate) const MIN_LEVEL: u32 = 100;
const DISARM_CHANCE: f64 = 0.33;
/// Inventory slots outside the hotbar.
const STORAGE_SLOTS: std::ops::Range<u32> = 9..36;
const MAX_TRANSFER_ATTEMPTS: usize = 3;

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
    let storage = inventory.as_inventory();
    for _ in 0..MAX_TRANSFER_ATTEMPTS {
        let hand_slot = u32::from(inventory.get_selected_slot());
        let Some(expected_source) = storage.get_item(hand_slot) else {
            return;
        };
        let amount = expected_source.get_count().await;
        if amount == 0 {
            return;
        }
        let Some(destination_slot) = STORAGE_SLOTS
            .into_iter()
            .find(|&slot| storage.get_item(slot).is_none())
        else {
            return;
        };
        match storage
            .transfer_to(
                &storage,
                InventoryTransfer {
                    source_slot: hand_slot,
                    expected_source,
                    destination_slot,
                    expected_destination: None,
                    amount,
                },
            )
            .await
        {
            Ok(()) => return,
            Err(TransactionError::Mismatch) => continue,
            Err(
                TransactionError::Busy | TransactionError::Disconnected | TransactionError::NoSpace,
            ) => return,
            Err(error) => {
                tracing::warn!(?error, "Disarm inventory transfer failed");
                return;
            }
        }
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
