use std::array;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use pumpkin_plugin_api::common::ClickType;
use pumpkin_plugin_api::gui::Gui;
use pumpkin_plugin_api::item_stack::DataComponentValue;
use pumpkin_plugin_api::scheduler::schedule_delayed_task;
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::wit::pumpkin::plugin::sounds::SoundCategory;
use pumpkin_plugin_api::{Inventory, Item, ItemStack, Player, Screen};

use super::repair;
use crate::i18n;
use crate::skills::skill_manager::player_uuid;

pub(crate) const CHEST_ROWS: usize = 3;
pub(crate) const CHEST_COLUMNS: usize = 9;
pub(crate) const CHEST_SIZE: usize = CHEST_ROWS * CHEST_COLUMNS;

/// Second-row slots left empty in an anvil-like layout (two inputs on the left, one output on the right).
pub(crate) const FIRST_INPUT_SLOT: usize = 10;
pub(crate) const SECOND_INPUT_SLOT: usize = 12;
pub(crate) const OUTPUT_SLOT: usize = 16;
pub(crate) const INPUT_SLOTS: [usize; 2] = [FIRST_INPUT_SLOT, SECOND_INPUT_SLOT];
pub(crate) const RESERVED_SLOTS: [usize; 3] = [FIRST_INPUT_SLOT, SECOND_INPUT_SLOT, OUTPUT_SLOT];

const WINDOW_TITLE_KEY: &str = "forging.window_title";
const FILLER_COUNT: u8 = 1;
const FILLER_NAME: &str = " ";
const REFRESH_DELAY_TICKS: u64 = 1;
const ANVIL_USE_SOUND: &str = "minecraft:block.anvil.use";
const ANVIL_SOUND_VOLUME: f32 = 1.0;
const ANVIL_SOUND_PITCH: f32 = 1.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ClickAction {
    Allow,
    AllowAndRefresh,
    TakeOutput,
    Cancel,
}

struct ForgingSession {
    inventory: Arc<Inventory>,
    refresh_scheduled: bool,
}

/// Tracks players who currently have a forging window open.
#[derive(Default)]
pub(crate) struct ForgingSessions {
    active_count: AtomicUsize,
    open: Mutex<HashMap<u128, ForgingSession>>,
}

impl ForgingSessions {
    /// Lock-free check used as the fast path in high-frequency inventory events.
    pub(crate) fn has_active(&self) -> bool {
        self.active_count.load(Ordering::Relaxed) > 0
    }

    pub(crate) fn is_open(&self, uuid: u128) -> bool {
        self.open
            .lock()
            .expect("forging sessions lock")
            .contains_key(&uuid)
    }

    fn track(&self, uuid: u128, inventory: Arc<Inventory>) -> Option<Arc<Inventory>> {
        let mut open = self.open.lock().expect("forging sessions lock");
        let previous = open
            .insert(
                uuid,
                ForgingSession {
                    inventory,
                    refresh_scheduled: false,
                },
            )
            .map(|session| session.inventory);
        self.active_count.store(open.len(), Ordering::Relaxed);
        previous
    }

    fn take(&self, uuid: u128) -> Option<Arc<Inventory>> {
        let mut open = self.open.lock().expect("forging sessions lock");
        let removed = open.remove(&uuid).map(|session| session.inventory);
        self.active_count.store(open.len(), Ordering::Relaxed);
        removed
    }

    fn inventory(&self, uuid: u128) -> Option<Arc<Inventory>> {
        self.open
            .lock()
            .expect("forging sessions lock")
            .get(&uuid)
            .map(|session| Arc::clone(&session.inventory))
    }

    /// Schedules a deduplicated next-tick refresh of the output preview slot.
    pub(crate) fn schedule_refresh(self: &Arc<Self>, uuid: u128) {
        let should_schedule = {
            let mut open = self.open.lock().expect("forging sessions lock");
            if let Some(session) = open.get_mut(&uuid)
                && !session.refresh_scheduled
            {
                session.refresh_scheduled = true;
                true
            } else {
                false
            }
        };
        if !should_schedule {
            return;
        }
        let sessions = Arc::clone(self);
        schedule_delayed_task(REFRESH_DELAY_TICKS, move |_server| {
            sessions.refresh_preview(uuid);
        });
    }

    fn refresh_preview(&self, uuid: u128) {
        let inventory = {
            let mut open = self.open.lock().expect("forging sessions lock");
            let Some(session) = open.get_mut(&uuid) else {
                return;
            };
            session.refresh_scheduled = false;
            Arc::clone(&session.inventory)
        };
        let preview = match (
            inventory.get_item(FIRST_INPUT_SLOT as u32),
            inventory.get_item(SECOND_INPUT_SLOT as u32),
        ) {
            (Some(first), Some(second)) => repair::plan_repair(&first, &second)
                .map(|plan| repair::build_repaired_stack(&first, plan.new_damage)),
            _ => None,
        };
        inventory.set_item(OUTPUT_SLOT as u32, preview);
    }

    /// Re-validates the live input slots, consumes inputs, and gives the repaired tool to the player.
    pub(crate) fn take_output(&self, player: &Player, uuid: u128) {
        let Some(inventory) = self.inventory(uuid) else {
            return;
        };
        let (Some(first), Some(second)) = (
            inventory.get_item(FIRST_INPUT_SLOT as u32),
            inventory.get_item(SECOND_INPUT_SLOT as u32),
        ) else {
            inventory.set_item(OUTPUT_SLOT as u32, None);
            return;
        };
        let Some(plan) = repair::plan_repair(&first, &second) else {
            inventory.set_item(OUTPUT_SLOT as u32, None);
            return;
        };
        let storage = player.get_inventory().as_inventory();
        let Some(target_slot) =
            (0..storage.get_size()).find(|&index| storage.get_item(index).is_none())
        else {
            return;
        };
        let repaired = repair::build_repaired_stack(&first, plan.new_damage);
        let remaining = second.get_count().saturating_sub(plan.consumed);

        // Consume inputs before granting the output so a re-entrant click cannot duplicate items.
        inventory.set_item(FIRST_INPUT_SLOT as u32, None);
        if remaining == 0 {
            inventory.set_item(SECOND_INPUT_SLOT as u32, None);
        } else {
            second.set_count(remaining);
            inventory.set_item(SECOND_INPUT_SLOT as u32, Some(second));
        }
        inventory.set_item(OUTPUT_SLOT as u32, None);
        storage.set_item(target_slot, Some(repaired));

        player.get_world().play_custom_sound(
            ANVIL_USE_SOUND,
            SoundCategory::Blocks,
            player.get_position(),
            ANVIL_SOUND_VOLUME,
            ANVIL_SOUND_PITCH,
        );
    }

    /// Closes a tracked forging session, clears the preview slot, and returns input items.
    pub(crate) fn close_for_player(&self, player: &Player) {
        if !self.has_active() {
            return;
        }
        let Some(inventory) = self.take(player_uuid(player)) else {
            return;
        };
        return_input_items(player, &inventory);
    }
}

/// Classifies a click in an open forging window in O(1) without host calls.
pub(crate) fn classify_click(raw_slot: i16, click_type: ClickType) -> ClickAction {
    if raw_slot > 26 {
        return ClickAction::AllowAndRefresh;
    }
    let slot = raw_slot as usize;
    if INPUT_SLOTS.contains(&slot) {
        if click_type == ClickType::DoubleClick {
            ClickAction::Cancel
        } else {
            ClickAction::AllowAndRefresh
        }
    } else if slot == OUTPUT_SLOT {
        if matches!(
            click_type,
            ClickType::Left | ClickType::Right | ClickType::ShiftLeft | ClickType::ShiftRight
        ) {
            ClickAction::TakeOutput
        } else {
            ClickAction::Cancel
        }
    } else if slot < CHEST_SIZE
        || matches!(
            click_type,
            ClickType::ShiftLeft | ClickType::ShiftRight | ClickType::DoubleClick
        )
    {
        ClickAction::Cancel
    } else {
        ClickAction::Allow
    }
}

fn return_input_items(player: &Player, window_inventory: &Inventory) {
    // Discard the virtual preview slot so players cannot duplicate outputs on close.
    window_inventory.set_item(OUTPUT_SLOT as u32, None);

    let storage = player.get_inventory().as_inventory();
    let storage_size = storage.get_size();
    let mut next_slot = 0;

    for &slot in &INPUT_SLOTS {
        let Some(stack) = window_inventory.remove_item(slot as u32) else {
            continue;
        };
        let empty_slot = (next_slot..storage_size).find(|&index| storage.get_item(index).is_none());
        if let Some(target_slot) = empty_slot {
            storage.set_item(target_slot, Some(stack));
            next_slot = target_slot + 1;
        } else {
            tracing::warn!(
                slot,
                item = %stack.get_registry_key(),
                count = stack.get_count(),
                "Player inventory full while returning forging item"
            );
        }
    }
}

/// Reusable item template that captures the resolved item key and serialized data components once.
pub(crate) struct ItemTemplate {
    registry_key: &'static str,
    count: u8,
    components: Vec<DataComponentValue>,
}

impl ItemTemplate {
    fn from_item(item: Item, count: u8, configure: impl FnOnce(&ItemStack)) -> Self {
        let registry_key = item.resource_location();
        let prototype = ItemStack::new(registry_key, count);
        configure(&prototype);
        let components = prototype.get_components();
        Self {
            registry_key,
            count,
            components,
        }
    }

    fn instantiate(&self) -> ItemStack {
        let stack = ItemStack::new(self.registry_key, self.count);
        for component in &self.components {
            stack.set_component(component.component, &component.value);
        }
        stack
    }
}

/// Pre-built small-chest template for the forging menu.
pub(crate) struct ChestWindowTemplate {
    screen: Screen,
    title_key: &'static str,
    slots: [Option<Arc<ItemTemplate>>; CHEST_SIZE],
}

impl ChestWindowTemplate {
    /// Builds the forging chest window template once, pre-serializing the filler pane's components.
    pub(crate) fn forging() -> Self {
        let filler = Arc::new(ItemTemplate::from_item(
            Item::GrayStainedGlassPane,
            FILLER_COUNT,
            |stack| {
                stack.set_custom_name(Some(TextComponent::text(FILLER_NAME)));
            },
        ));
        Self::from_filler(filler)
    }

    fn from_filler(filler: Arc<ItemTemplate>) -> Self {
        Self {
            screen: Screen::Generic9x3,
            title_key: WINDOW_TITLE_KEY,
            slots: array::from_fn(|slot| {
                (!RESERVED_SLOTS.contains(&slot)).then(|| Arc::clone(&filler))
            }),
        }
    }

    pub(crate) fn open(&self, player: &Player, sessions: &ForgingSessions) {
        let messages = i18n::for_player(player);
        let title = TextComponent::text(messages.text(self.title_key));
        let gui = Gui::new(self.screen, title);
        gui.set_allow_grab_items(true);
        gui.set_allow_put_items(true);
        for (slot, item) in self.slots.iter().enumerate() {
            if let Some(item) = item {
                gui.set_item(slot as u32, item.instantiate());
            }
        }
        let inventory = Arc::new(gui.get_inventory());
        player.open_gui(gui);
        if let Some(previous) = sessions.track(player_uuid(player), inventory) {
            return_input_items(player, &previous);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_template() -> (Arc<ItemTemplate>, ChestWindowTemplate) {
        let filler = Arc::new(ItemTemplate {
            registry_key: Item::GrayStainedGlassPane.resource_location(),
            count: FILLER_COUNT,
            components: Vec::new(),
        });
        let window = ChestWindowTemplate::from_filler(Arc::clone(&filler));
        (filler, window)
    }

    #[test]
    fn fills_small_chest_and_reserves_three_second_row_slots() {
        let (filler, window) = test_template();
        assert_eq!(window.screen, Screen::Generic9x3);
        assert_eq!(window.slots.len(), 27);

        let empty_slots = window
            .slots
            .iter()
            .enumerate()
            .filter_map(|(slot, item)| item.is_none().then_some(slot))
            .collect::<Vec<_>>();
        assert_eq!(empty_slots, vec![10, 12, 16]);
        for &slot in &empty_slots {
            assert_eq!(slot / CHEST_COLUMNS, 1);
        }

        let filled_count = window
            .slots
            .iter()
            .filter_map(Option::as_ref)
            .inspect(|item| assert!(Arc::ptr_eq(item, &filler)))
            .count();
        assert_eq!(filled_count, CHEST_SIZE - RESERVED_SLOTS.len());
    }

    #[test]
    fn classifies_input_output_filler_and_player_clicks() {
        assert_eq!(classify_click(-999, ClickType::Left), ClickAction::Allow);

        for slot in 0..CHEST_SIZE as i16 {
            let index = slot as usize;
            if INPUT_SLOTS.contains(&index) {
                assert_eq!(
                    classify_click(slot, ClickType::Left),
                    ClickAction::AllowAndRefresh
                );
                assert_eq!(
                    classify_click(slot, ClickType::Right),
                    ClickAction::AllowAndRefresh
                );
                assert_eq!(
                    classify_click(slot, ClickType::ShiftLeft),
                    ClickAction::AllowAndRefresh
                );
                assert_eq!(
                    classify_click(slot, ClickType::NumberKey),
                    ClickAction::AllowAndRefresh
                );
                assert_eq!(
                    classify_click(slot, ClickType::DoubleClick),
                    ClickAction::Cancel
                );
            } else if index == OUTPUT_SLOT {
                assert_eq!(
                    classify_click(slot, ClickType::Left),
                    ClickAction::TakeOutput
                );
                assert_eq!(
                    classify_click(slot, ClickType::Right),
                    ClickAction::TakeOutput
                );
                assert_eq!(
                    classify_click(slot, ClickType::ShiftLeft),
                    ClickAction::TakeOutput
                );
                assert_eq!(
                    classify_click(slot, ClickType::ShiftRight),
                    ClickAction::TakeOutput
                );
                assert_eq!(
                    classify_click(slot, ClickType::NumberKey),
                    ClickAction::Cancel
                );
                assert_eq!(classify_click(slot, ClickType::Drop), ClickAction::Cancel);
                assert_eq!(
                    classify_click(slot, ClickType::DoubleClick),
                    ClickAction::Cancel
                );
            } else {
                assert_eq!(classify_click(slot, ClickType::Left), ClickAction::Cancel);
                assert_eq!(
                    classify_click(slot, ClickType::ShiftLeft),
                    ClickAction::Cancel
                );
            }
        }

        assert_eq!(classify_click(27, ClickType::Left), ClickAction::Allow);
        assert_eq!(classify_click(27, ClickType::Right), ClickAction::Allow);
        assert_eq!(classify_click(27, ClickType::NumberKey), ClickAction::Allow);
        assert_eq!(
            classify_click(27, ClickType::ShiftLeft),
            ClickAction::Cancel
        );
        assert_eq!(
            classify_click(27, ClickType::ShiftRight),
            ClickAction::Cancel
        );
        assert_eq!(
            classify_click(27, ClickType::DoubleClick),
            ClickAction::Cancel
        );
    }
}
