use std::array;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use pumpkin_plugin_api::common::ClickType;
use pumpkin_plugin_api::gui::Gui;
use pumpkin_plugin_api::item_stack::DataComponentValue;
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::{Inventory, Item, ItemStack, Player, Screen};

use crate::i18n;
use crate::skills::skill_manager::player_uuid;

pub(crate) const CHEST_ROWS: usize = 3;
pub(crate) const CHEST_COLUMNS: usize = 9;
pub(crate) const CHEST_SIZE: usize = CHEST_ROWS * CHEST_COLUMNS;

/// Second-row slots left empty in an anvil-like layout (two inputs on the left, one output on the right).
pub(crate) const FIRST_INPUT_SLOT: usize = 10;
pub(crate) const SECOND_INPUT_SLOT: usize = 12;
pub(crate) const OUTPUT_SLOT: usize = 16;
pub(crate) const RESERVED_SLOTS: [usize; 3] = [FIRST_INPUT_SLOT, SECOND_INPUT_SLOT, OUTPUT_SLOT];

const WINDOW_TITLE_KEY: &str = "forging.window_title";
const FILLER_COUNT: u8 = 1;
const FILLER_NAME: &str = " ";

/// Tracks players who currently have a forging window open.
#[derive(Default)]
pub(crate) struct ForgingSessions {
    active_count: AtomicUsize,
    open: Mutex<HashMap<u128, Inventory>>,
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

    fn track(&self, uuid: u128, inventory: Inventory) -> Option<Inventory> {
        let mut open = self.open.lock().expect("forging sessions lock");
        let previous = open.insert(uuid, inventory);
        self.active_count.store(open.len(), Ordering::Relaxed);
        previous
    }

    fn take(&self, uuid: u128) -> Option<Inventory> {
        let mut open = self.open.lock().expect("forging sessions lock");
        let removed = open.remove(&uuid);
        self.active_count.store(open.len(), Ordering::Relaxed);
        removed
    }

    /// Closes a tracked forging session and returns any items left in the reserved slots.
    pub(crate) fn close_for_player(&self, player: &Player) {
        if !self.has_active() {
            return;
        }
        let Some(inventory) = self.take(player_uuid(player)) else {
            return;
        };
        return_reserved_items(player, &inventory);
    }
}

pub(crate) fn should_cancel_click(raw_slot: i16, click_type: ClickType) -> bool {
    if raw_slot < 0 {
        return false;
    }
    let slot = raw_slot as usize;
    if slot < CHEST_SIZE {
        !RESERVED_SLOTS.contains(&slot) || click_type == ClickType::DoubleClick
    } else {
        matches!(
            click_type,
            ClickType::ShiftLeft | ClickType::ShiftRight | ClickType::DoubleClick
        )
    }
}

fn return_reserved_items(player: &Player, window_inventory: &Inventory) {
    let storage = player.get_inventory().as_inventory();
    let storage_size = storage.get_size();
    let mut next_slot = 0;

    for &slot in &RESERVED_SLOTS {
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
        let inventory = gui.get_inventory();
        if let Some(previous) = sessions.track(player_uuid(player), inventory) {
            return_reserved_items(player, &previous);
        }
        player.open_gui(gui);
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
    fn click_rules_protect_filler_panes_and_allow_reserved_slots() {
        assert!(!should_cancel_click(-999, ClickType::Left));

        for slot in 0..CHEST_SIZE as i16 {
            let reserved = RESERVED_SLOTS.contains(&(slot as usize));
            assert_eq!(should_cancel_click(slot, ClickType::Left), !reserved);
            assert_eq!(should_cancel_click(slot, ClickType::Right), !reserved);
            assert_eq!(should_cancel_click(slot, ClickType::ShiftLeft), !reserved);
            assert_eq!(should_cancel_click(slot, ClickType::NumberKey), !reserved);
            assert!(should_cancel_click(slot, ClickType::DoubleClick));
        }

        assert!(!should_cancel_click(27, ClickType::Left));
        assert!(!should_cancel_click(27, ClickType::Right));
        assert!(!should_cancel_click(27, ClickType::NumberKey));
        assert!(should_cancel_click(27, ClickType::ShiftLeft));
        assert!(should_cancel_click(27, ClickType::ShiftRight));
        assert!(should_cancel_click(27, ClickType::DoubleClick));
    }
}
