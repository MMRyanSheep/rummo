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
use pumpkin_plugin_api::{Inventory, ItemStack, Player, Screen};

use super::repair::{self, RepairPlan};
use super::{ForgingOperation, classify_operation};
use crate::i18n::{self, Messages};
use crate::skills::skill_manager::{SkillManager, SkillType, player_uuid};

pub(crate) const CHEST_ROWS: usize = 3;
pub(crate) const CHEST_COLUMNS: usize = 9;
pub(crate) const CHEST_SIZE: usize = CHEST_ROWS * CHEST_COLUMNS;

/// Second-row slots left empty in an anvil-like layout (two inputs, a forge button, and one output).
pub(crate) const FIRST_INPUT_SLOT: usize = 10;
pub(crate) const SECOND_INPUT_SLOT: usize = 12;
pub(crate) const FORGE_BUTTON_SLOT: usize = 14;
pub(crate) const OUTPUT_SLOT: usize = 16;
pub(crate) const INPUT_SLOTS: [usize; 2] = [FIRST_INPUT_SLOT, SECOND_INPUT_SLOT];
pub(crate) const RESERVED_SLOTS: [usize; 3] = [FIRST_INPUT_SLOT, SECOND_INPUT_SLOT, OUTPUT_SLOT];

const WINDOW_TITLE_KEY: &str = "forging.window_title";
const BUTTON_READY_KEY: &str = "forging.button_ready";
const BUTTON_INVALID_KEY: &str = "forging.button_invalid";
const GRAY_PANE_KEY: &str = "minecraft:gray_stained_glass_pane";
const GREEN_PANE_KEY: &str = "minecraft:green_stained_glass_pane";
const RED_PANE_KEY: &str = "minecraft:red_stained_glass_pane";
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
    ShiftFromPlayer,
    TriggerForge,
    TakeOutput,
    Cancel,
}

struct ButtonTemplates {
    ready: ItemTemplate,
    invalid: ItemTemplate,
}

impl ButtonTemplates {
    async fn for_messages(messages: &Messages) -> Self {
        let ready_text = messages.text(BUTTON_READY_KEY);
        let invalid_text = messages.text(BUTTON_INVALID_KEY);
        Self {
            ready: ItemTemplate::named(GREEN_PANE_KEY, FILLER_COUNT, ready_text).await,
            invalid: ItemTemplate::named(RED_PANE_KEY, FILLER_COUNT, invalid_text).await,
        }
    }

    async fn instantiate(&self, ready: bool) -> ItemStack {
        if ready {
            self.ready.instantiate().await
        } else {
            self.invalid.instantiate().await
        }
    }
}

struct ForgingSession {
    inventory: Arc<Inventory>,
    buttons: Arc<ButtonTemplates>,
    button_ready: bool,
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

    fn track(
        &self,
        uuid: u128,
        inventory: Arc<Inventory>,
        buttons: Arc<ButtonTemplates>,
    ) -> Option<Arc<Inventory>> {
        let mut open = self.open.lock().expect("forging sessions lock");
        let previous = open
            .insert(
                uuid,
                ForgingSession {
                    inventory,
                    buttons,
                    button_ready: false,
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

    fn session_handles(&self, uuid: u128) -> Option<(Arc<Inventory>, Arc<ButtonTemplates>)> {
        self.open
            .lock()
            .expect("forging sessions lock")
            .get(&uuid)
            .map(|session| (Arc::clone(&session.inventory), Arc::clone(&session.buttons)))
    }

    /// Schedules a deduplicated next-tick update of the green/red forge button.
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
        schedule_delayed_task(REFRESH_DELAY_TICKS, move |_server| async move {
            sessions.refresh_button(uuid).await;
        });
    }

    async fn refresh_button(&self, uuid: u128) {
        let (inventory, buttons) = {
            let mut open = self.open.lock().expect("forging sessions lock");
            let Some(session) = open.get_mut(&uuid) else {
                return;
            };
            session.refresh_scheduled = false;
            (Arc::clone(&session.inventory), Arc::clone(&session.buttons))
        };
        let can_output = if inventory.get_item(OUTPUT_SLOT as u32).is_none()
            && let (Some(first), Some(second)) = (
                inventory.get_item(FIRST_INPUT_SLOT as u32),
                inventory.get_item(SECOND_INPUT_SLOT as u32),
            ) {
            // Whether an operation exists does not depend on the forging level.
            classify_operation(&first, &second, 1).await.is_some()
        } else {
            false
        };
        self.set_button_state(uuid, &inventory, &buttons, can_output)
            .await;
    }

    async fn set_button_state(
        &self,
        uuid: u128,
        inventory: &Inventory,
        buttons: &ButtonTemplates,
        ready: bool,
    ) {
        let changed = {
            let mut open = self.open.lock().expect("forging sessions lock");
            if let Some(session) = open.get_mut(&uuid)
                && session.button_ready != ready
            {
                session.button_ready = ready;
                true
            } else {
                false
            }
        };
        if changed {
            inventory
                .set_item(
                    FORGE_BUTTON_SLOT as u32,
                    Some(buttons.instantiate(ready).await),
                )
                .await;
        }
    }

    /// Classifies the live input slots and outputs the forged item into `OUTPUT_SLOT`.
    pub(crate) async fn trigger_forge(&self, player: &Player, uuid: u128) {
        let Some((inventory, buttons)) = self.session_handles(uuid) else {
            return;
        };
        if inventory.get_item(OUTPUT_SLOT as u32).is_some() {
            self.set_button_state(uuid, &inventory, &buttons, false)
                .await;
            return;
        }
        let (Some(first), Some(second)) = (
            inventory.get_item(FIRST_INPUT_SLOT as u32),
            inventory.get_item(SECOND_INPUT_SLOT as u32),
        ) else {
            self.set_button_state(uuid, &inventory, &buttons, false)
                .await;
            return;
        };
        let level = match SkillManager::get_skill(player, SkillType::Forging) {
            Ok(skill) => skill.level,
            Err(error) => {
                tracing::error!(%error, "Failed to read forging level for repair");
                self.set_button_state(uuid, &inventory, &buttons, false)
                    .await;
                return;
            }
        };
        let Some(operation) = classify_operation(&first, &second, level).await else {
            self.set_button_state(uuid, &inventory, &buttons, false)
                .await;
            return;
        };
        match operation {
            ForgingOperation::ItemRepair(plan) => {
                execute_item_repair(player, &inventory, &first, second, plan, level).await;
            }
        }
        self.set_button_state(uuid, &inventory, &buttons, false)
            .await;
    }

    /// Returns whether at least one forging input slot is empty.
    pub(crate) fn has_empty_input_slot(&self, uuid: u128) -> bool {
        let Some((inventory, _)) = self.session_handles(uuid) else {
            return false;
        };
        INPUT_SLOTS
            .iter()
            .any(|&slot| inventory.get_item(slot as u32).is_none())
    }

    /// Closes a tracked forging session and returns any items left in the input or output slots.
    pub(crate) async fn close_for_player(&self, player: &Player) {
        if !self.has_active() {
            return;
        }
        let Some(inventory) = self.take(player_uuid(player)) else {
            return;
        };
        return_reserved_items(player, &inventory).await;
    }
}

async fn execute_item_repair(
    player: &Player,
    inventory: &Inventory,
    first: &ItemStack,
    second: ItemStack,
    plan: RepairPlan,
    level: u32,
) {
    let first_key = first.get_registry_key().await;
    let experience = repair::tool_spec(&first_key).map_or(0, |spec| {
        repair::repair_experience(spec.material, plan.restored)
    });
    let repaired = repair::build_repaired_stack(first, plan.new_damage).await;
    repair::try_upgrade_random_enchantment(&repaired, level).await;
    let remaining = second.get_count().await.saturating_sub(plan.consumed);

    // Consume inputs before writing the output so a re-entrant click cannot duplicate items.
    inventory.set_item(FIRST_INPUT_SLOT as u32, None).await;
    if remaining == 0 {
        inventory.set_item(SECOND_INPUT_SLOT as u32, None).await;
    } else {
        second.set_count(remaining).await;
        inventory
            .set_item(SECOND_INPUT_SLOT as u32, Some(second))
            .await;
    }
    inventory.set_item(OUTPUT_SLOT as u32, Some(repaired)).await;

    if experience > 0
        && let Err(error) = SkillManager::add_exp(player, SkillType::Forging, experience)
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
}

/// Classifies a click in an open forging window in O(1) without host calls.
pub(crate) fn classify_click(raw_slot: i16, click_type: ClickType) -> ClickAction {
    if raw_slot < 0 {
        return ClickAction::Allow;
    }
    let slot = raw_slot as usize;
    if INPUT_SLOTS.contains(&slot) {
        if click_type == ClickType::DoubleClick {
            ClickAction::Cancel
        } else {
            ClickAction::AllowAndRefresh
        }
    } else if slot == FORGE_BUTTON_SLOT {
        if matches!(
            click_type,
            ClickType::Left | ClickType::Right | ClickType::ShiftLeft | ClickType::ShiftRight
        ) {
            ClickAction::TriggerForge
        } else {
            ClickAction::Cancel
        }
    } else if slot == OUTPUT_SLOT {
        if matches!(
            click_type,
            ClickType::Left
                | ClickType::Right
                | ClickType::ShiftLeft
                | ClickType::ShiftRight
                | ClickType::Drop
                | ClickType::ControlDrop
        ) {
            ClickAction::TakeOutput
        } else {
            ClickAction::Cancel
        }
    } else if slot < CHEST_SIZE || click_type == ClickType::DoubleClick {
        ClickAction::Cancel
    } else if matches!(click_type, ClickType::ShiftLeft | ClickType::ShiftRight) {
        ClickAction::ShiftFromPlayer
    } else {
        ClickAction::Allow
    }
}

async fn return_reserved_items(player: &Player, window_inventory: &Inventory) {
    let storage = player.get_inventory().as_inventory();
    let storage_size = storage.get_size();
    let mut next_slot = 0;

    for &slot in &RESERVED_SLOTS {
        let Some(stack) = window_inventory.remove_item(slot as u32).await else {
            continue;
        };
        let empty_slot = (next_slot..storage_size).find(|&index| storage.get_item(index).is_none());
        if let Some(target_slot) = empty_slot {
            storage.set_item(target_slot, Some(stack)).await;
            next_slot = target_slot + 1;
        } else {
            let item = stack.get_registry_key().await;
            let count = stack.get_count().await;
            tracing::warn!(
                slot,
                %item,
                count,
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
    async fn named(registry_key: &'static str, count: u8, name: &str) -> Self {
        let prototype = ItemStack::new(registry_key, count);
        prototype
            .set_custom_name(Some(TextComponent::text(name)))
            .await;
        let components = prototype.get_components().await;
        Self {
            registry_key,
            count,
            components,
        }
    }

    async fn instantiate(&self) -> ItemStack {
        let stack = ItemStack::new(self.registry_key, self.count);
        for component in &self.components {
            stack
                .set_component(component.component, component.value.clone())
                .await;
        }
        stack
    }
}

/// Pre-built small-chest template for the forging menu.
pub(crate) struct ChestWindowTemplate {
    screen: Screen,
    title_key: &'static str,
    slots: [Option<Arc<ItemTemplate>>; CHEST_SIZE],
    button_cache: Mutex<HashMap<usize, Arc<ButtonTemplates>>>,
}

impl ChestWindowTemplate {
    /// Builds the forging chest window template once, pre-serializing the filler pane's components.
    pub(crate) async fn forging() -> Self {
        let filler = Arc::new(ItemTemplate::named(GRAY_PANE_KEY, FILLER_COUNT, FILLER_NAME).await);
        Self::from_filler(filler)
    }

    fn from_filler(filler: Arc<ItemTemplate>) -> Self {
        Self {
            screen: Screen::Generic9x3,
            title_key: WINDOW_TITLE_KEY,
            slots: array::from_fn(|slot| {
                (!RESERVED_SLOTS.contains(&slot) && slot != FORGE_BUTTON_SLOT)
                    .then(|| Arc::clone(&filler))
            }),
            button_cache: Mutex::new(HashMap::new()),
        }
    }

    async fn buttons_for(&self, messages: &Arc<Messages>) -> Arc<ButtonTemplates> {
        let key = Arc::as_ptr(messages) as usize;
        if let Some(cached) = self
            .button_cache
            .lock()
            .expect("forging button cache lock")
            .get(&key)
            .cloned()
        {
            return cached;
        }
        let built = Arc::new(ButtonTemplates::for_messages(messages).await);
        let mut cache = self.button_cache.lock().expect("forging button cache lock");
        Arc::clone(cache.entry(key).or_insert(built))
    }

    pub(crate) async fn open(&self, player: &Player, sessions: &ForgingSessions) {
        let messages = i18n::for_player(player);
        let buttons = self.buttons_for(&messages).await;
        let title = TextComponent::text(messages.text(self.title_key));
        let gui = Gui::new(self.screen, title);
        gui.set_allow_grab_items(true).await;
        gui.set_allow_put_items(true).await;
        for (slot, item) in self.slots.iter().enumerate() {
            if let Some(item) = item {
                gui.set_item(slot as u32, item.instantiate().await).await;
            }
        }
        gui.set_item(FORGE_BUTTON_SLOT as u32, buttons.instantiate(false).await)
            .await;
        let inventory = Arc::new(gui.get_inventory().await);
        player.open_gui(gui).await;
        if let Some(previous) = sessions.track(player_uuid(player), inventory, buttons) {
            return_reserved_items(player, &previous).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_template() -> (Arc<ItemTemplate>, ChestWindowTemplate) {
        let filler = Arc::new(ItemTemplate {
            registry_key: GRAY_PANE_KEY,
            count: FILLER_COUNT,
            components: Vec::new(),
        });
        let window = ChestWindowTemplate::from_filler(Arc::clone(&filler));
        (filler, window)
    }

    #[test]
    fn fills_small_chest_and_reserves_inputs_button_and_output() {
        let (filler, window) = test_template();
        assert_eq!(window.screen, Screen::Generic9x3);
        assert_eq!(window.slots.len(), 27);

        let non_filler_slots = window
            .slots
            .iter()
            .enumerate()
            .filter_map(|(slot, item)| item.is_none().then_some(slot))
            .collect::<Vec<_>>();
        assert_eq!(non_filler_slots, vec![10, 12, 14, 16]);
        for &slot in &non_filler_slots {
            assert_eq!(slot / CHEST_COLUMNS, 1);
        }

        let filled_count = window
            .slots
            .iter()
            .filter_map(Option::as_ref)
            .inspect(|item| assert!(Arc::ptr_eq(item, &filler)))
            .count();
        assert_eq!(filled_count, CHEST_SIZE - RESERVED_SLOTS.len() - 1);
    }

    #[test]
    fn classifies_input_button_output_filler_and_player_clicks() {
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
            } else if index == FORGE_BUTTON_SLOT {
                assert_eq!(
                    classify_click(slot, ClickType::Left),
                    ClickAction::TriggerForge
                );
                assert_eq!(
                    classify_click(slot, ClickType::Right),
                    ClickAction::TriggerForge
                );
                assert_eq!(
                    classify_click(slot, ClickType::ShiftLeft),
                    ClickAction::TriggerForge
                );
                assert_eq!(
                    classify_click(slot, ClickType::ShiftRight),
                    ClickAction::TriggerForge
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
                    classify_click(slot, ClickType::Drop),
                    ClickAction::TakeOutput
                );
                assert_eq!(
                    classify_click(slot, ClickType::ControlDrop),
                    ClickAction::TakeOutput
                );
                assert_eq!(
                    classify_click(slot, ClickType::NumberKey),
                    ClickAction::Cancel
                );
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
            ClickAction::ShiftFromPlayer
        );
        assert_eq!(
            classify_click(27, ClickType::ShiftRight),
            ClickAction::ShiftFromPlayer
        );
        assert_eq!(
            classify_click(27, ClickType::DoubleClick),
            ClickAction::Cancel
        );
    }
}
