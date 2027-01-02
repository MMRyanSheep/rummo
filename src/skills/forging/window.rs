use std::sync::Arc;

use pumpkin_plugin_api::inventory::SlotEditBatch;
use pumpkin_plugin_api::wit::pumpkin::plugin::sounds::SoundCategory;
use pumpkin_plugin_api::{Inventory, Player, Screen};

use super::recipes;
use super::repair;
use super::{ForgingOperation, classify_operation};
use crate::skills::skill_manager::{SkillManager, SkillType};
use crate::ui::chest_window::{
    ANVIL_SOUND_PITCH, ANVIL_SOUND_VOLUME, ANVIL_USE_SOUND, ActionOutcome, ButtonSpec, CHEST_SIZE,
    ChestWindow, ChestWindowHandler, ChestWindowLayout, GREEN_PANE_KEY, RED_PANE_KEY,
    outcome_from_transaction_error,
};

/// Second-row slots left empty in an anvil-like layout (two inputs, a forge button, and one output).
pub(crate) const FIRST_INPUT_SLOT: usize = 10;
pub(crate) const SECOND_INPUT_SLOT: usize = 12;
pub(crate) const FORGE_BUTTON_SLOT: usize = 14;
pub(crate) const OUTPUT_SLOT: usize = 16;
pub(crate) const INPUT_SLOTS: [usize; 2] = [FIRST_INPUT_SLOT, SECOND_INPUT_SLOT];
pub(crate) const OUTPUT_SLOTS: [usize; 1] = [OUTPUT_SLOT];

const WINDOW_TITLE_KEY: &str = "forging.window_title";
const BUTTON_READY_KEY: &str = "forging.button_ready";
const BUTTON_INVALID_KEY: &str = "forging.button_invalid";

pub(crate) type ForgingWindow = ChestWindow<ForgingHandler>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ForgingButton {
    Ready,
    Invalid,
}

impl ButtonSpec for ForgingButton {
    const ALL: &'static [Self] = &[Self::Ready, Self::Invalid];
    const INITIAL: Self = Self::Invalid;

    fn slot_index(self) -> u32 {
        self as u32
    }

    fn pane_key(self) -> &'static str {
        match self {
            Self::Ready => GREEN_PANE_KEY,
            Self::Invalid => RED_PANE_KEY,
        }
    }

    fn text_key(self) -> &'static str {
        match self {
            Self::Ready => BUTTON_READY_KEY,
            Self::Invalid => BUTTON_INVALID_KEY,
        }
    }
}

#[derive(Default)]
pub(crate) struct ForgingHandler;

impl ForgingHandler {
    pub(crate) async fn new_window() -> Arc<ForgingWindow> {
        Arc::new(ChestWindow::new(Self).await)
    }
}

impl ChestWindowHandler for ForgingHandler {
    type Button = ForgingButton;

    const LAYOUT: ChestWindowLayout = ChestWindowLayout {
        screen: Screen::Generic9x3,
        size: CHEST_SIZE,
        input_slots: &INPUT_SLOTS,
        action_button_slot: FORGE_BUTTON_SLOT,
        output_slots: &OUTPUT_SLOTS,
        title_key: WINDOW_TITLE_KEY,
        name: "forging",
    };

    async fn evaluate_button(&self, _uuid: u128, inventory: &Inventory) -> ForgingButton {
        if inventory.get_item(OUTPUT_SLOT as u32).is_none()
            && let (Some(first), Some(second)) = (
                inventory.get_item(FIRST_INPUT_SLOT as u32),
                inventory.get_item(SECOND_INPUT_SLOT as u32),
            )
            // Whether an operation exists does not depend on the forging level.
            && classify_operation(&first, &second, 1).await.is_some()
        {
            ForgingButton::Ready
        } else {
            ForgingButton::Invalid
        }
    }

    async fn execute_action(
        &self,
        player: &Player,
        uuid: u128,
        inventory: &Inventory,
    ) -> ActionOutcome<ForgingButton> {
        if inventory.get_item(OUTPUT_SLOT as u32).is_some() {
            return ActionOutcome::Done {
                next_button: ForgingButton::Invalid,
                committed: false,
            };
        }
        let (Some(first), Some(second)) = (
            inventory.get_item(FIRST_INPUT_SLOT as u32),
            inventory.get_item(SECOND_INPUT_SLOT as u32),
        ) else {
            return ActionOutcome::Done {
                next_button: ForgingButton::Invalid,
                committed: false,
            };
        };

        let level = match SkillManager::get_level_by_uuid(uuid, SkillType::Forging) {
            Ok(level) => level,
            Err(error) => {
                tracing::error!(%error, "Failed to read forging level for repair");
                return ActionOutcome::Done {
                    next_button: ForgingButton::Invalid,
                    committed: false,
                };
            }
        };

        let Some(operation) = classify_operation(&first, &second, level).await else {
            return ActionOutcome::Done {
                next_button: ForgingButton::Invalid,
                committed: false,
            };
        };

        let (output, remaining_count, experience) = match operation {
            ForgingOperation::ItemRepair(planned) => {
                let experience = repair::repair_experience(planned.material, planned.plan.restored);
                let repaired = repair::build_repaired_stack(&first, planned.plan.new_damage).await;
                repair::try_upgrade_random_enchantment(&repaired, level).await;
                let remaining_count = planned.material_count.saturating_sub(planned.plan.consumed);
                (repaired, remaining_count, experience)
            }
            ForgingOperation::AutoSmeltInfusion { remaining_coal } => {
                let infused = recipes::build_auto_smelt_stack(&first).await;
                (infused, remaining_coal, 0)
            }
        };

        let remaining_stack = if remaining_count > 0 {
            Some(second.with_count(remaining_count).await)
        } else {
            None
        };

        let commit = SlotEditBatch::new()
            .replace(FIRST_INPUT_SLOT as u32, Some(first), None)
            .replace(SECOND_INPUT_SLOT as u32, Some(second), remaining_stack)
            .replace(OUTPUT_SLOT as u32, None, Some(output))
            .commit(inventory)
            .await;

        match commit {
            Ok(()) => {
                if experience > 0
                    && let Err(error) = SkillManager::add_exp_with_uuid(
                        player,
                        uuid,
                        SkillType::Forging,
                        experience,
                    )
                {
                    tracing::error!(%error, "Failed to add forging experience");
                }
                player.get_world().play_custom_sound(
                    ANVIL_USE_SOUND,
                    SoundCategory::Blocks,
                    player.get_position(),
                    ANVIL_SOUND_VOLUME,
                    ANVIL_SOUND_PITCH,
                );
                ActionOutcome::Done {
                    next_button: ForgingButton::Invalid,
                    committed: true,
                }
            }
            Err(error) => outcome_from_transaction_error(Self::LAYOUT.name, error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::chest_window::CHEST_COLUMNS;

    #[test]
    fn fills_small_chest_and_reserves_inputs_button_and_output() {
        let layout = ForgingHandler::LAYOUT;
        assert_eq!(layout.screen, Screen::Generic9x3);
        assert_eq!(layout.size, 27);

        let non_filler_slots: Vec<_> = (0..layout.size)
            .filter(|&slot| !layout.is_filler_slot(slot))
            .collect();
        assert_eq!(non_filler_slots, vec![10, 12, 14, 16]);
        for slot in non_filler_slots {
            assert_eq!(slot / CHEST_COLUMNS, 1);
        }

        assert!(layout.is_monitored_slot(FIRST_INPUT_SLOT as u32));
        assert!(layout.is_monitored_slot(SECOND_INPUT_SLOT as u32));
        assert!(layout.is_monitored_slot(OUTPUT_SLOT as u32));
        assert!(!layout.is_monitored_slot(FORGE_BUTTON_SLOT as u32));
        assert!(!layout.is_monitored_slot(0));
    }

    #[test]
    fn button_states_match_their_prototype_slots() {
        for (slot, &state) in ForgingButton::ALL.iter().enumerate() {
            assert_eq!(state.slot_index() as usize, slot);
        }
        assert!(ForgingButton::ALL.len() <= CHEST_COLUMNS);
    }
}
