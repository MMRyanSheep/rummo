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
use pumpkin_plugin_api::{Inventory, ItemStack, Player, Screen, Server};

use super::repair::{self, RepairPlan};
use super::{ForgingOperation, classify_operation};
use crate::i18n::{self, Messages};
use crate::skills::skill_manager::{SkillManager, SkillType, player_uuid, to_pumpkin_uuid};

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SessionClickState {
    None,
    Interactive,
    Busy,
}

enum BeginOpen<I> {
    Busy,
    Started(Option<I>),
}

enum SessionEntry<I, B> {
    Opening { leave_requested: bool },
    Open(ForgingSession<I, B>),
}

struct ForgingSession<I, B> {
    id: u64,
    inventory: I,
    buttons: B,
    button_ready: bool,
    refresh_scheduled: bool,
    forging: bool,
    pending_close: bool,
}

struct SessionTable<I, B> {
    next_id: u64,
    entries: HashMap<u128, SessionEntry<I, B>>,
}

impl<I, B> Default for SessionTable<I, B> {
    fn default() -> Self {
        Self {
            next_id: 0,
            entries: HashMap::new(),
        }
    }
}

impl<I: Clone, B: Clone> SessionTable<I, B> {
    fn len(&self) -> usize {
        self.entries.len()
    }

    fn click_state(&self, uuid: u128) -> SessionClickState {
        match self.entries.get(&uuid) {
            None => SessionClickState::None,
            Some(SessionEntry::Opening { .. }) => SessionClickState::Busy,
            Some(SessionEntry::Open(session)) if session.forging || session.pending_close => {
                SessionClickState::Busy
            }
            Some(SessionEntry::Open(_)) => SessionClickState::Interactive,
        }
    }

    fn begin_open(&mut self, uuid: u128) -> BeginOpen<I> {
        match self.entries.get(&uuid) {
            Some(SessionEntry::Opening { .. }) => return BeginOpen::Busy,
            Some(SessionEntry::Open(session)) if session.forging || session.pending_close => {
                return BeginOpen::Busy;
            }
            _ => {}
        }
        let previous = match self.entries.insert(
            uuid,
            SessionEntry::Opening {
                leave_requested: false,
            },
        ) {
            Some(SessionEntry::Open(session)) => Some(session.inventory),
            _ => None,
        };
        BeginOpen::Started(previous)
    }

    fn is_opening_active(&self, uuid: u128) -> bool {
        matches!(
            self.entries.get(&uuid),
            Some(SessionEntry::Opening {
                leave_requested: false
            })
        )
    }

    fn cancel_open(&mut self, uuid: u128) {
        if matches!(self.entries.get(&uuid), Some(SessionEntry::Opening { .. })) {
            self.entries.remove(&uuid);
        }
    }

    fn finish_open(&mut self, uuid: u128, inventory: I, buttons: B) -> Result<u64, I> {
        let can_open = matches!(
            self.entries.get(&uuid),
            Some(SessionEntry::Opening {
                leave_requested: false
            })
        );
        if !can_open {
            self.cancel_open(uuid);
            return Err(inventory);
        }
        self.next_id = self.next_id.wrapping_add(1);
        let id = self.next_id;
        self.entries.insert(
            uuid,
            SessionEntry::Open(ForgingSession {
                id,
                inventory,
                buttons,
                button_ready: false,
                refresh_scheduled: false,
                forging: false,
                pending_close: false,
            }),
        );
        Ok(id)
    }

    fn close_window(&mut self, uuid: u128) -> Option<I> {
        match self.entries.get_mut(&uuid) {
            Some(SessionEntry::Open(session)) if session.forging => {
                session.pending_close = true;
                None
            }
            Some(SessionEntry::Open(_)) => match self.entries.remove(&uuid) {
                Some(SessionEntry::Open(session)) => Some(session.inventory),
                _ => None,
            },
            // Ignore close events for an earlier screen fired while a new forging window is opening.
            Some(SessionEntry::Opening { .. }) | None => None,
        }
    }

    fn leave_player(&mut self, uuid: u128) -> Option<I> {
        match self.entries.get_mut(&uuid) {
            Some(SessionEntry::Opening { leave_requested }) => {
                *leave_requested = true;
                None
            }
            Some(SessionEntry::Open(session)) if session.forging => {
                session.pending_close = true;
                None
            }
            Some(SessionEntry::Open(_)) => match self.entries.remove(&uuid) {
                Some(SessionEntry::Open(session)) => Some(session.inventory),
                _ => None,
            },
            None => None,
        }
    }

    fn interactive_inventory(&self, uuid: u128) -> Option<I> {
        match self.entries.get(&uuid) {
            Some(SessionEntry::Open(session)) if !session.forging && !session.pending_close => {
                Some(session.inventory.clone())
            }
            _ => None,
        }
    }

    fn schedule_refresh(&mut self, uuid: u128) -> bool {
        if let Some(SessionEntry::Open(session)) = self.entries.get_mut(&uuid)
            && !session.forging
            && !session.pending_close
            && !session.refresh_scheduled
        {
            session.refresh_scheduled = true;
            true
        } else {
            false
        }
    }

    fn take_refresh(&mut self, uuid: u128) -> Option<(u64, I, B)> {
        let Some(SessionEntry::Open(session)) = self.entries.get_mut(&uuid) else {
            return None;
        };
        session.refresh_scheduled = false;
        if session.forging || session.pending_close {
            return None;
        }
        Some((
            session.id,
            session.inventory.clone(),
            session.buttons.clone(),
        ))
    }

    fn update_button_ready(&mut self, uuid: u128, session_id: u64, ready: bool) -> bool {
        if let Some(SessionEntry::Open(session)) = self.entries.get_mut(&uuid)
            && session.id == session_id
            && !session.forging
            && !session.pending_close
            && session.button_ready != ready
        {
            session.button_ready = ready;
            true
        } else {
            false
        }
    }

    fn begin_forge(&mut self, uuid: u128) -> Option<(u64, I, B)> {
        let Some(SessionEntry::Open(session)) = self.entries.get_mut(&uuid) else {
            return None;
        };
        if session.forging || session.pending_close {
            return None;
        }
        session.forging = true;
        Some((
            session.id,
            session.inventory.clone(),
            session.buttons.clone(),
        ))
    }

    fn can_commit_forge(&self, uuid: u128, session_id: u64) -> bool {
        matches!(
            self.entries.get(&uuid),
            Some(SessionEntry::Open(session))
                if session.id == session_id && session.forging && !session.pending_close
        )
    }

    fn finish_forge(&mut self, uuid: u128, session_id: u64) -> Option<I> {
        let should_close = match self.entries.get_mut(&uuid) {
            Some(SessionEntry::Open(session)) if session.id == session_id => {
                if session.pending_close {
                    true
                } else {
                    session.forging = false;
                    false
                }
            }
            _ => return None,
        };
        if should_close {
            match self.entries.remove(&uuid) {
                Some(SessionEntry::Open(session)) => Some(session.inventory),
                _ => None,
            }
        } else {
            None
        }
    }
}

/// Tracks players who currently have a forging window open.
#[derive(Default)]
pub(crate) struct ForgingSessions {
    active_count: AtomicUsize,
    open: Mutex<SessionTable<Arc<Inventory>, Arc<ButtonTemplates>>>,
}

impl ForgingSessions {
    /// Lock-free check used as the fast path in high-frequency inventory events.
    pub(crate) fn has_active(&self) -> bool {
        self.active_count.load(Ordering::Relaxed) > 0
    }

    pub(crate) fn click_state(&self, uuid: u128) -> SessionClickState {
        self.open
            .lock()
            .expect("forging sessions lock")
            .click_state(uuid)
    }

    fn begin_open(&self, uuid: u128) -> BeginOpen<Arc<Inventory>> {
        let mut open = self.open.lock().expect("forging sessions lock");
        let result = open.begin_open(uuid);
        self.active_count.store(open.len(), Ordering::Relaxed);
        result
    }

    fn is_opening_active(&self, uuid: u128) -> bool {
        self.open
            .lock()
            .expect("forging sessions lock")
            .is_opening_active(uuid)
    }

    fn cancel_open(&self, uuid: u128) {
        let mut open = self.open.lock().expect("forging sessions lock");
        open.cancel_open(uuid);
        self.active_count.store(open.len(), Ordering::Relaxed);
    }

    fn finish_open(
        &self,
        uuid: u128,
        inventory: Arc<Inventory>,
        buttons: Arc<ButtonTemplates>,
    ) -> Result<u64, Arc<Inventory>> {
        let mut open = self.open.lock().expect("forging sessions lock");
        let result = open.finish_open(uuid, inventory, buttons);
        self.active_count.store(open.len(), Ordering::Relaxed);
        result
    }

    fn finish_forge(&self, uuid: u128, session_id: u64) -> Option<Arc<Inventory>> {
        let mut open = self.open.lock().expect("forging sessions lock");
        let removed = open.finish_forge(uuid, session_id);
        self.active_count.store(open.len(), Ordering::Relaxed);
        removed
    }

    /// Schedules a deduplicated next-tick update of the green/red forge button.
    pub(crate) fn schedule_refresh(self: &Arc<Self>, uuid: u128) {
        let should_schedule = self
            .open
            .lock()
            .expect("forging sessions lock")
            .schedule_refresh(uuid);
        if !should_schedule {
            return;
        }
        let sessions = Arc::clone(self);
        schedule_delayed_task(REFRESH_DELAY_TICKS, move |_server| async move {
            sessions.refresh_button(uuid).await;
        });
    }

    async fn refresh_button(&self, uuid: u128) {
        let Some((session_id, inventory, buttons)) = self
            .open
            .lock()
            .expect("forging sessions lock")
            .take_refresh(uuid)
        else {
            return;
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
        self.set_button_state(uuid, session_id, &inventory, &buttons, can_output)
            .await;
    }

    async fn set_button_state(
        &self,
        uuid: u128,
        session_id: u64,
        inventory: &Inventory,
        buttons: &ButtonTemplates,
        ready: bool,
    ) {
        let changed = self
            .open
            .lock()
            .expect("forging sessions lock")
            .update_button_ready(uuid, session_id, ready);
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
        let Some((session_id, inventory, buttons)) = self
            .open
            .lock()
            .expect("forging sessions lock")
            .begin_forge(uuid)
        else {
            return;
        };
        let forge_guard = ForgeGuard::new(self, uuid, session_id);

        if inventory.get_item(OUTPUT_SLOT as u32).is_none()
            && let (Some(first), Some(second)) = (
                inventory.get_item(FIRST_INPUT_SLOT as u32),
                inventory.get_item(SECOND_INPUT_SLOT as u32),
            )
        {
            match SkillManager::get_skill(player, SkillType::Forging) {
                Ok(skill) => {
                    if let Some(operation) = classify_operation(&first, &second, skill.level).await
                    {
                        match operation {
                            ForgingOperation::ItemRepair(plan) => {
                                self.execute_item_repair(
                                    player,
                                    uuid,
                                    session_id,
                                    &inventory,
                                    &first,
                                    &second,
                                    plan,
                                    skill.level,
                                )
                                .await;
                            }
                        }
                    }
                }
                Err(error) => {
                    tracing::error!(%error, "Failed to read forging level for repair");
                }
            }
        }

        let closed_inventory = forge_guard.finish();
        if let Some(closed_inventory) = closed_inventory {
            return_reserved_items(player, &closed_inventory).await;
            return;
        }
        self.set_button_state(uuid, session_id, &inventory, &buttons, false)
            .await;
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Repair commit needs session ownership checks alongside the prepared inputs."
    )]
    async fn execute_item_repair(
        &self,
        player: &Player,
        uuid: u128,
        session_id: u64,
        inventory: &Inventory,
        first: &ItemStack,
        second: &ItemStack,
        plan: RepairPlan,
        level: u32,
    ) {
        let first_key = first.get_registry_key().await;
        let experience = repair::tool_spec(&first_key).map_or(0, |spec| {
            repair::repair_experience(spec.material, plan.restored)
        });
        let repaired = repair::build_repaired_stack(first, plan.new_damage).await;
        repair::try_upgrade_random_enchantment(&repaired, level).await;
        let remaining_count = second.get_count().await.saturating_sub(plan.consumed);
        let remaining_stack = if remaining_count > 0 {
            Some(second.with_count(remaining_count).await)
        } else {
            None
        };

        let can_commit = self
            .open
            .lock()
            .expect("forging sessions lock")
            .can_commit_forge(uuid, session_id);
        if !can_commit {
            return;
        }
        let mut slots = inventory.get_all_items();
        if slots.len() < CHEST_SIZE
            || slots[OUTPUT_SLOT].is_some()
            || slots[FIRST_INPUT_SLOT].is_none()
            || slots[SECOND_INPUT_SLOT].is_none()
        {
            return;
        }

        // Apply all three slot updates in one host call so no await separates consuming inputs from writing output.
        slots[FIRST_INPUT_SLOT] = None;
        slots[SECOND_INPUT_SLOT] = remaining_stack;
        slots[OUTPUT_SLOT] = Some(repaired);
        inventory.set_all_items(slots).await;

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

    /// Returns whether at least one forging input slot is empty.
    pub(crate) fn has_empty_input_slot(&self, uuid: u128) -> bool {
        let Some(inventory) = self
            .open
            .lock()
            .expect("forging sessions lock")
            .interactive_inventory(uuid)
        else {
            return false;
        };
        INPUT_SLOTS
            .iter()
            .any(|&slot| inventory.get_item(slot as u32).is_none())
    }

    /// Closes a tracked forging session from an inventory close event and returns reserved items.
    pub(crate) async fn close_for_player(&self, player: &Player) {
        if !self.has_active() {
            return;
        }
        let inventory = {
            let mut open = self.open.lock().expect("forging sessions lock");
            let removed = open.close_window(player_uuid(player));
            self.active_count.store(open.len(), Ordering::Relaxed);
            removed
        };
        if let Some(inventory) = inventory {
            return_reserved_items(player, &inventory).await;
        }
    }

    /// Cleans up a tracked or opening forging session when the player disconnects.
    pub(crate) async fn on_player_leave(&self, player: &Player) {
        if !self.has_active() {
            return;
        }
        let inventory = {
            let mut open = self.open.lock().expect("forging sessions lock");
            let removed = open.leave_player(player_uuid(player));
            self.active_count.store(open.len(), Ordering::Relaxed);
            removed
        };
        if let Some(inventory) = inventory {
            return_reserved_items(player, &inventory).await;
        }
    }
}

struct OpenGuard<'a> {
    sessions: &'a ForgingSessions,
    uuid: u128,
    active: bool,
}

impl<'a> OpenGuard<'a> {
    fn new(sessions: &'a ForgingSessions, uuid: u128) -> Self {
        Self {
            sessions,
            uuid,
            active: true,
        }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for OpenGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            self.sessions.cancel_open(self.uuid);
        }
    }
}

struct ForgeGuard<'a> {
    sessions: &'a ForgingSessions,
    uuid: u128,
    session_id: u64,
    active: bool,
}

impl<'a> ForgeGuard<'a> {
    fn new(sessions: &'a ForgingSessions, uuid: u128, session_id: u64) -> Self {
        Self {
            sessions,
            uuid,
            session_id,
            active: true,
        }
    }

    fn finish(mut self) -> Option<Arc<Inventory>> {
        self.active = false;
        self.sessions.finish_forge(self.uuid, self.session_id)
    }
}

impl Drop for ForgeGuard<'_> {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        if let Some(closed_inventory) = self.sessions.finish_forge(self.uuid, self.session_id) {
            let uuid = to_pumpkin_uuid(self.uuid);
            schedule_delayed_task(REFRESH_DELAY_TICKS, move |server| async move {
                if let Some(player) = server.get_player_by_uuid(uuid) {
                    return_reserved_items(&player, &closed_inventory).await;
                }
            });
        }
    }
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

    pub(crate) async fn open(&self, server: &Server, player: &Player, sessions: &ForgingSessions) {
        let uuid = player_uuid(player);
        let previous = match sessions.begin_open(uuid) {
            BeginOpen::Busy => return,
            BeginOpen::Started(previous) => previous,
        };
        let mut open_guard = OpenGuard::new(sessions, uuid);
        if let Some(previous) = previous {
            return_reserved_items(player, &previous).await;
        }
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
        if !sessions.is_opening_active(uuid)
            || !server
                .get_player_by_uuid(player.get_id())
                .is_some_and(|online| online.as_entity().get_id() == player.as_entity().get_id())
        {
            return;
        }
        player.open_gui(gui).await;
        if !server
            .get_player_by_uuid(player.get_id())
            .is_some_and(|online| online.as_entity().get_id() == player.as_entity().get_id())
            || !player.has_open_inventory()
        {
            open_guard.disarm();
            sessions.cancel_open(uuid);
            return_reserved_items(player, &inventory).await;
            return;
        }
        open_guard.disarm();
        if let Err(closed_inventory) = sessions.finish_open(uuid, inventory, buttons) {
            return_reserved_items(player, &closed_inventory).await;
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

    #[test]
    fn serializes_opening_forging_and_cleanup_ownership() {
        let mut table = SessionTable::<u32, ()>::default();
        let uuid = 42;

        // Opening blocks clicks and concurrent opens, ignores old-window closes, and transitions to open.
        assert!(matches!(table.begin_open(uuid), BeginOpen::Started(None)));
        assert_eq!(table.click_state(uuid), SessionClickState::Busy);
        assert!(matches!(table.begin_open(uuid), BeginOpen::Busy));
        assert_eq!(table.close_window(uuid), None);
        assert!(table.is_opening_active(uuid));

        let first_id = table.finish_open(uuid, 1, ()).unwrap();
        assert_eq!(table.click_state(uuid), SessionClickState::Interactive);

        // Active forge claims exclusive ownership and defers close until finish_forge.
        let (forge_id, forge_inv, ()) = table.begin_forge(uuid).unwrap();
        assert_eq!(forge_id, first_id);
        assert_eq!(forge_inv, 1);
        assert_eq!(table.click_state(uuid), SessionClickState::Busy);
        assert!(table.begin_forge(uuid).is_none());
        assert!(matches!(table.begin_open(uuid), BeginOpen::Busy));
        assert!(table.can_commit_forge(uuid, first_id));

        assert_eq!(table.close_window(uuid), None);
        assert!(!table.can_commit_forge(uuid, first_id));
        assert_eq!(table.finish_forge(uuid, first_id), Some(1));
        assert_eq!(table.click_state(uuid), SessionClickState::None);
        assert_eq!(table.len(), 0);
    }

    #[test]
    fn aborts_opening_session_when_player_leaves_mid_open() {
        let mut table = SessionTable::<u32, ()>::default();
        let uuid = 7;

        assert!(matches!(table.begin_open(uuid), BeginOpen::Started(None)));
        assert_eq!(table.leave_player(uuid), None);
        assert!(!table.is_opening_active(uuid));
        assert_eq!(table.finish_open(uuid, 99, ()), Err(99));
        assert_eq!(table.click_state(uuid), SessionClickState::None);
        assert_eq!(table.len(), 0);
    }

    #[test]
    fn replaces_idle_session_and_rejects_stale_button_updates() {
        let mut table = SessionTable::<u32, ()>::default();
        let uuid = 9;

        assert!(matches!(table.begin_open(uuid), BeginOpen::Started(None)));
        let old_id = table.finish_open(uuid, 10, ()).unwrap();

        assert!(matches!(
            table.begin_open(uuid),
            BeginOpen::Started(Some(10))
        ));
        let new_id = table.finish_open(uuid, 20, ()).unwrap();
        assert_ne!(old_id, new_id);
        assert!(!table.update_button_ready(uuid, old_id, true));
        assert!(table.update_button_ready(uuid, new_id, true));
        assert_eq!(table.close_window(uuid), Some(20));
        assert_eq!(table.len(), 0);
    }

    #[test]
    fn open_guard_releases_opening_slot_on_drop() {
        let sessions = ForgingSessions::default();
        let uuid = 101;
        assert!(matches!(
            sessions.begin_open(uuid),
            BeginOpen::Started(None)
        ));
        {
            let _guard = OpenGuard::new(&sessions, uuid);
            assert_eq!(sessions.click_state(uuid), SessionClickState::Busy);
            assert!(sessions.has_active());
        }
        assert_eq!(sessions.click_state(uuid), SessionClickState::None);
        assert!(!sessions.has_active());
    }
}
