use std::sync::Arc;

use pumpkin_plugin_api::inventory::SlotEditBatch;
use pumpkin_plugin_api::wit::pumpkin::plugin::sounds::SoundCategory;
use pumpkin_plugin_api::{Inventory, ItemStack, Player, Screen};

use super::arcane;
use super::calculator::{self, SalvageCheck};
use super::config::SalvageConfig;
use crate::skills::skill_manager::{ChildSkillType, SkillManager};
use crate::ui::chest_window::{
    ANVIL_SOUND_PITCH, ANVIL_SOUND_VOLUME, ANVIL_USE_SOUND, ActionOutcome, ButtonSpec, CHEST_SIZE,
    ChestWindow, ChestWindowHandler, ChestWindowLayout, GREEN_PANE_KEY, RED_PANE_KEY,
    outcome_from_transaction_error,
};

/// Middle-row layout: input slot, salvage button, material output, and enchanted book output.
pub(crate) const INPUT_SLOT: usize = 10;
pub(crate) const SALVAGE_BUTTON_SLOT: usize = 12;
pub(crate) const MATERIAL_OUTPUT_SLOT: usize = 14;
pub(crate) const BOOK_OUTPUT_SLOT: usize = 16;
pub(crate) const INPUT_SLOTS: [usize; 1] = [INPUT_SLOT];
pub(crate) const OUTPUT_SLOTS: [usize; 2] = [MATERIAL_OUTPUT_SLOT, BOOK_OUTPUT_SLOT];

const WINDOW_TITLE_KEY: &str = "salvage.window_title";
const BUTTON_READY_KEY: &str = "salvage.button_ready";
const BUTTON_INVALID_KEY: &str = "salvage.button_invalid";
const BUTTON_LEVEL_TOO_LOW_KEY: &str = "salvage.button_level_too_low";
const BUTTON_DAMAGED_LOCKED_KEY: &str = "salvage.button_damaged_locked";
const BUTTON_TOO_DAMAGED_KEY: &str = "salvage.button_too_damaged";
const BUTTON_OUTPUT_FULL_KEY: &str = "salvage.button_output_full";

pub(crate) type SalvageWindow = ChestWindow<SalvageHandler>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ButtonState {
    Ready,
    Invalid,
    LevelTooLow,
    DamagedLocked,
    TooDamaged,
    OutputFull,
}

impl From<&SalvageCheck> for ButtonState {
    fn from(check: &SalvageCheck) -> Self {
        match check {
            SalvageCheck::Ready(_) => Self::Ready,
            SalvageCheck::InvalidItem => Self::Invalid,
            SalvageCheck::LevelTooLow { .. } => Self::LevelTooLow,
            SalvageCheck::DamagedLocked { .. } => Self::DamagedLocked,
            SalvageCheck::TooDamaged => Self::TooDamaged,
        }
    }
}

impl ButtonSpec for ButtonState {
    const ALL: &'static [Self] = &[
        Self::Ready,
        Self::Invalid,
        Self::LevelTooLow,
        Self::DamagedLocked,
        Self::TooDamaged,
        Self::OutputFull,
    ];
    const INITIAL: Self = Self::Invalid;

    fn slot_index(self) -> u32 {
        self as u32
    }

    fn pane_key(self) -> &'static str {
        match self {
            Self::Ready => GREEN_PANE_KEY,
            _ => RED_PANE_KEY,
        }
    }

    fn text_key(self) -> &'static str {
        match self {
            Self::Ready => BUTTON_READY_KEY,
            Self::Invalid => BUTTON_INVALID_KEY,
            Self::LevelTooLow => BUTTON_LEVEL_TOO_LOW_KEY,
            Self::DamagedLocked => BUTTON_DAMAGED_LOCKED_KEY,
            Self::TooDamaged => BUTTON_TOO_DAMAGED_KEY,
            Self::OutputFull => BUTTON_OUTPUT_FULL_KEY,
        }
    }
}

pub(crate) struct SalvageHandler {
    config: Arc<SalvageConfig>,
}

impl SalvageHandler {
    pub(crate) async fn new_window(config: Arc<SalvageConfig>) -> Arc<SalvageWindow> {
        Arc::new(ChestWindow::new(Self { config }).await)
    }
}

impl ChestWindowHandler for SalvageHandler {
    type Button = ButtonState;

    const LAYOUT: ChestWindowLayout = ChestWindowLayout {
        screen: Screen::Generic9x3,
        size: CHEST_SIZE,
        input_slots: &INPUT_SLOTS,
        action_button_slot: SALVAGE_BUTTON_SLOT,
        output_slots: &OUTPUT_SLOTS,
        title_key: WINDOW_TITLE_KEY,
        name: "salvage",
    };

    async fn evaluate_button(&self, uuid: u128, inventory: &Inventory) -> ButtonState {
        if has_output_items(inventory) {
            return ButtonState::OutputFull;
        }
        let Some(input) = inventory.get_item(INPUT_SLOT as u32) else {
            return ButtonState::Invalid;
        };
        match SkillManager::get_child_level_by_uuid(uuid, ChildSkillType::Salvage) {
            Ok(level) => {
                let check = calculator::plan_salvage(&self.config, &input, level).await;
                ButtonState::from(&check)
            }
            Err(error) => {
                tracing::error!(%error, "Failed to read salvage level for button refresh");
                ButtonState::Invalid
            }
        }
    }

    async fn execute_action(
        &self,
        player: &Player,
        uuid: u128,
        inventory: &Inventory,
    ) -> ActionOutcome<ButtonState> {
        if has_output_items(inventory) {
            return ActionOutcome::Done {
                next_button: ButtonState::OutputFull,
                committed: false,
            };
        }
        let Some(input) = inventory.get_item(INPUT_SLOT as u32) else {
            return ActionOutcome::Done {
                next_button: ButtonState::Invalid,
                committed: false,
            };
        };

        let level = match SkillManager::get_child_level_by_uuid(uuid, ChildSkillType::Salvage) {
            Ok(level) => level,
            Err(error) => {
                tracing::error!(%error, "Failed to read salvage level");
                return ActionOutcome::Done {
                    next_button: ButtonState::Invalid,
                    committed: false,
                };
            }
        };

        let check = calculator::plan_salvage(&self.config, &input, level).await;
        let planned = match check {
            SalvageCheck::Ready(planned) => planned,
            other => {
                return ActionOutcome::Done {
                    next_button: ButtonState::from(&other),
                    committed: false,
                };
            }
        };

        let enchantments = if level >= self.config.arcane_salvage.unlock_level {
            input.get_enchantments().await
        } else {
            Vec::new()
        };
        let extracted = arcane::extract_enchantments(
            &self.config.arcane_salvage,
            &enchantments,
            level,
            fastrand::f64,
        );
        let book = arcane::build_enchanted_book(&extracted);
        let materials = ItemStack::new(&planned.material, planned.quantity);

        let commit = SlotEditBatch::new()
            .replace(INPUT_SLOT as u32, Some(input), None)
            .replace(MATERIAL_OUTPUT_SLOT as u32, None, Some(materials))
            .replace(BOOK_OUTPUT_SLOT as u32, None, book)
            .commit(inventory)
            .await;

        match commit {
            Ok(()) => {
                player.get_world().play_custom_sound(
                    ANVIL_USE_SOUND,
                    SoundCategory::Blocks,
                    player.get_position(),
                    ANVIL_SOUND_VOLUME,
                    ANVIL_SOUND_PITCH,
                );
                ActionOutcome::Done {
                    next_button: ButtonState::OutputFull,
                    committed: true,
                }
            }
            Err(error) => outcome_from_transaction_error(Self::LAYOUT.name, error),
        }
    }
}

fn has_output_items(window_inventory: &Inventory) -> bool {
    OUTPUT_SLOTS
        .iter()
        .any(|&slot| window_inventory.get_item(slot as u32).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::chest_window::CHEST_COLUMNS;

    #[test]
    fn fills_small_chest_and_reserves_input_button_and_outputs() {
        let layout = SalvageHandler::LAYOUT;
        assert_eq!(layout.screen, Screen::Generic9x3);
        assert_eq!(layout.size, 27);

        let non_filler_slots: Vec<_> = (0..layout.size)
            .filter(|&slot| !layout.is_filler_slot(slot))
            .collect();
        assert_eq!(non_filler_slots, vec![10, 12, 14, 16]);
        for slot in non_filler_slots {
            assert_eq!(slot / CHEST_COLUMNS, 1);
        }

        assert!(layout.is_monitored_slot(INPUT_SLOT as u32));
        assert!(layout.is_monitored_slot(MATERIAL_OUTPUT_SLOT as u32));
        assert!(layout.is_monitored_slot(BOOK_OUTPUT_SLOT as u32));
        assert!(!layout.is_monitored_slot(SALVAGE_BUTTON_SLOT as u32));
        assert!(!layout.is_monitored_slot(0));
    }

    #[test]
    fn button_states_match_their_prototype_slots() {
        for (slot, &state) in ButtonState::ALL.iter().enumerate() {
            assert_eq!(state.slot_index() as usize, slot);
        }
        assert!(ButtonState::ALL.len() <= CHEST_COLUMNS);
    }
}
