use std::array;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use pumpkin_plugin_api::common::{ClickType, NbtTree};
use pumpkin_plugin_api::gui::Gui;
use pumpkin_plugin_api::item_stack::DataComponentValue;
use pumpkin_plugin_api::scheduler::schedule_delayed_task;
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::wit::pumpkin::plugin::sounds::SoundCategory;
use pumpkin_plugin_api::{Inventory, ItemStack, Player, Screen, Server, uuid};

use super::arcane;
use super::calculator::{self, SalvageCheck};
use super::config::SalvageConfig;
use crate::fast_hash::{FxHashMap, FxHashSet};
use crate::i18n::{self, Messages};
use crate::skills::skill_manager::{ChildSkillType, SkillManager, player_uuid, to_pumpkin_uuid};

pub(crate) const CHEST_ROWS: usize = 3;
pub(crate) const CHEST_COLUMNS: usize = 9;
pub(crate) const CHEST_SIZE: usize = CHEST_ROWS * CHEST_COLUMNS;

/// Middle-row layout: input slot, salvage button, material output, and enchanted book output.
pub(crate) const INPUT_SLOT: usize = 10;
pub(crate) const SALVAGE_BUTTON_SLOT: usize = 12;
pub(crate) const MATERIAL_OUTPUT_SLOT: usize = 14;
pub(crate) const BOOK_OUTPUT_SLOT: usize = 16;
pub(crate) const OUTPUT_SLOTS: [usize; 2] = [MATERIAL_OUTPUT_SLOT, BOOK_OUTPUT_SLOT];
pub(crate) const RESERVED_SLOTS: [usize; 3] = [INPUT_SLOT, MATERIAL_OUTPUT_SLOT, BOOK_OUTPUT_SLOT];

const WINDOW_TITLE_KEY: &str = "salvage.window_title";
const BUTTON_READY_KEY: &str = "salvage.button_ready";
const BUTTON_INVALID_KEY: &str = "salvage.button_invalid";
const BUTTON_LEVEL_TOO_LOW_KEY: &str = "salvage.button_level_too_low";
const BUTTON_DAMAGED_LOCKED_KEY: &str = "salvage.button_damaged_locked";
const BUTTON_TOO_DAMAGED_KEY: &str = "salvage.button_too_damaged";
const BUTTON_OUTPUT_FULL_KEY: &str = "salvage.button_output_full";
const ITEMS_DROPPED_KEY: &str = "salvage.items_dropped";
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
    TriggerSalvage,
    TakeOutput,
    Cancel,
}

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

struct ButtonTemplates {
    ready: ItemTemplate,
    invalid: ItemTemplate,
    level_too_low: ItemTemplate,
    damaged_locked: ItemTemplate,
    too_damaged: ItemTemplate,
    output_full: ItemTemplate,
}

impl ButtonTemplates {
    async fn for_messages(messages: &Messages) -> Self {
        Self {
            ready: ItemTemplate::named(
                GREEN_PANE_KEY,
                FILLER_COUNT,
                messages.text(BUTTON_READY_KEY),
            )
            .await,
            invalid: ItemTemplate::named(
                RED_PANE_KEY,
                FILLER_COUNT,
                messages.text(BUTTON_INVALID_KEY),
            )
            .await,
            level_too_low: ItemTemplate::named(
                RED_PANE_KEY,
                FILLER_COUNT,
                messages.text(BUTTON_LEVEL_TOO_LOW_KEY),
            )
            .await,
            damaged_locked: ItemTemplate::named(
                RED_PANE_KEY,
                FILLER_COUNT,
                messages.text(BUTTON_DAMAGED_LOCKED_KEY),
            )
            .await,
            too_damaged: ItemTemplate::named(
                RED_PANE_KEY,
                FILLER_COUNT,
                messages.text(BUTTON_TOO_DAMAGED_KEY),
            )
            .await,
            output_full: ItemTemplate::named(
                RED_PANE_KEY,
                FILLER_COUNT,
                messages.text(BUTTON_OUTPUT_FULL_KEY),
            )
            .await,
        }
    }

    async fn instantiate(&self, state: ButtonState) -> ItemStack {
        match state {
            ButtonState::Ready => self.ready.instantiate().await,
            ButtonState::Invalid => self.invalid.instantiate().await,
            ButtonState::LevelTooLow => self.level_too_low.instantiate().await,
            ButtonState::DamagedLocked => self.damaged_locked.instantiate().await,
            ButtonState::TooDamaged => self.too_damaged.instantiate().await,
            ButtonState::OutputFull => self.output_full.instantiate().await,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SessionClickState {
    None,
    Interactive,
    Busy,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BeginOpen {
    Busy,
    Started { has_pending_returns: bool },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FinishSalvage {
    Missing,
    Open { generation: u64 },
    Closed { player_left: bool },
}

enum SessionEntry<I, B> {
    Opening {
        leave_requested: bool,
        previous: Option<SalvageSession<I, B>>,
    },
    Open(SalvageSession<I, B>),
}

struct SalvageSession<I, B> {
    id: u64,
    inventory: I,
    buttons: B,
    button_state: Option<ButtonState>,
    refresh_generation: u64,
    refresh_scheduled: bool,
    salvaging: bool,
    pending_close: bool,
    player_left: bool,
}

struct SessionTable<I, B> {
    next_id: u64,
    entries: FxHashMap<u128, SessionEntry<I, B>>,
    pending_returns: FxHashMap<u128, Vec<I>>,
    returning: FxHashSet<u128>,
}

impl<I, B> Default for SessionTable<I, B> {
    fn default() -> Self {
        Self {
            next_id: 0,
            entries: FxHashMap::default(),
            pending_returns: FxHashMap::default(),
            returning: FxHashSet::default(),
        }
    }
}

impl<I: Clone, B: Clone> SessionTable<I, B> {
    fn len(&self) -> usize {
        self.entries.len()
    }

    fn queue_pending_return(&mut self, uuid: u128, inventory: I) {
        self.pending_returns
            .entry(uuid)
            .or_default()
            .push(inventory);
    }

    fn has_pending_returns(&self, uuid: u128) -> bool {
        self.pending_returns
            .get(&uuid)
            .is_some_and(|inventories| !inventories.is_empty())
    }

    fn begin_return(&mut self, uuid: u128) -> bool {
        self.has_pending_returns(uuid) && self.returning.insert(uuid)
    }

    fn end_return(&mut self, uuid: u128) {
        self.returning.remove(&uuid);
    }

    fn next_pending_return(&self, uuid: u128) -> Option<I> {
        self.pending_returns
            .get(&uuid)
            .and_then(|inventories| inventories.first().cloned())
    }

    fn complete_pending_return(&mut self, uuid: u128, matches_front: impl FnOnce(&I) -> bool) {
        let remove_entry = if let Some(inventories) = self.pending_returns.get_mut(&uuid) {
            if inventories.first().is_some_and(matches_front) {
                inventories.remove(0);
            }
            inventories.is_empty()
        } else {
            false
        };
        if remove_entry {
            self.pending_returns.remove(&uuid);
        }
    }

    fn click_state(&self, uuid: u128) -> SessionClickState {
        match self.entries.get(&uuid) {
            None => SessionClickState::None,
            Some(SessionEntry::Opening { .. }) => SessionClickState::Busy,
            Some(SessionEntry::Open(session)) if session.salvaging || session.pending_close => {
                SessionClickState::Busy
            }
            Some(SessionEntry::Open(_)) => SessionClickState::Interactive,
        }
    }

    fn begin_open(&mut self, uuid: u128) -> BeginOpen {
        if self.click_state(uuid) == SessionClickState::Busy {
            return BeginOpen::Busy;
        }
        let previous = match self.entries.remove(&uuid) {
            Some(SessionEntry::Open(session)) => Some(session),
            _ => None,
        };
        self.entries.insert(
            uuid,
            SessionEntry::Opening {
                leave_requested: false,
                previous,
            },
        );
        BeginOpen::Started {
            has_pending_returns: self.has_pending_returns(uuid),
        }
    }

    fn is_opening_active(&self, uuid: u128) -> bool {
        matches!(
            self.entries.get(&uuid),
            Some(SessionEntry::Opening {
                leave_requested: false,
                ..
            })
        )
    }

    fn cancel_open(&mut self, uuid: u128) {
        if let Some(SessionEntry::Opening { previous, .. }) = self.entries.get_mut(&uuid) {
            if let Some(mut session) = previous.take() {
                session.refresh_scheduled = false;
                self.entries.insert(uuid, SessionEntry::Open(session));
            } else {
                self.entries.remove(&uuid);
            }
        }
    }

    fn finish_open(&mut self, uuid: u128, inventory: I, buttons: B) -> Result<u64, I> {
        if !self.is_opening_active(uuid) {
            self.cancel_open(uuid);
            return Err(inventory);
        }
        self.close_window(uuid);
        self.next_id = self.next_id.wrapping_add(1);
        let id = self.next_id;
        self.entries.insert(
            uuid,
            SessionEntry::Open(SalvageSession {
                id,
                inventory,
                buttons,
                button_state: Some(ButtonState::Invalid),
                refresh_generation: 0,
                refresh_scheduled: false,
                salvaging: false,
                pending_close: false,
                player_left: false,
            }),
        );
        Ok(id)
    }

    fn close_window(&mut self, uuid: u128) -> bool {
        match self.entries.get_mut(&uuid) {
            Some(SessionEntry::Open(session)) if session.salvaging => {
                session.pending_close = true;
                false
            }
            Some(SessionEntry::Open(_)) => {
                if let Some(SessionEntry::Open(session)) = self.entries.remove(&uuid) {
                    self.queue_pending_return(uuid, session.inventory);
                    return true;
                }
                false
            }
            Some(SessionEntry::Opening { previous, .. }) => {
                let Some(session) = previous.take() else {
                    return false;
                };
                self.queue_pending_return(uuid, session.inventory);
                true
            }
            None => false,
        }
    }

    fn leave_player(&mut self, uuid: u128) -> bool {
        match self.entries.get_mut(&uuid) {
            Some(SessionEntry::Opening {
                leave_requested, ..
            }) => {
                *leave_requested = true;
            }
            Some(SessionEntry::Open(session)) if session.salvaging => {
                session.player_left = true;
            }
            _ => {}
        }
        self.close_window(uuid)
    }

    fn interactive_inventory(&self, uuid: u128) -> Option<I> {
        match self.entries.get(&uuid) {
            Some(SessionEntry::Open(session)) if !session.salvaging && !session.pending_close => {
                Some(session.inventory.clone())
            }
            _ => None,
        }
    }

    fn schedule_refresh(&mut self, uuid: u128) -> bool {
        if let Some(SessionEntry::Open(session)) = self.entries.get_mut(&uuid)
            && !session.salvaging
            && !session.pending_close
        {
            session.refresh_generation = session.refresh_generation.wrapping_add(1);
            if !session.refresh_scheduled {
                session.refresh_scheduled = true;
                return true;
            }
        }
        false
    }

    fn take_refresh(&mut self, uuid: u128) -> Option<(u64, u64, I, B)> {
        let Some(SessionEntry::Open(session)) = self.entries.get_mut(&uuid) else {
            return None;
        };
        session.refresh_scheduled = false;
        if session.salvaging || session.pending_close {
            return None;
        }
        Some((
            session.id,
            session.refresh_generation,
            session.inventory.clone(),
            session.buttons.clone(),
        ))
    }

    fn can_apply_button_state(
        &self,
        uuid: u128,
        session_id: u64,
        generation: u64,
        state: ButtonState,
    ) -> bool {
        matches!(
            self.entries.get(&uuid),
            Some(SessionEntry::Open(session))
                if session.id == session_id
                    && session.refresh_generation == generation
                    && !session.salvaging
                    && !session.pending_close
                    && session.button_state != Some(state)
        )
    }

    fn update_button_state(
        &mut self,
        uuid: u128,
        session_id: u64,
        generation: u64,
        state: ButtonState,
    ) -> bool {
        if let Some(SessionEntry::Open(session)) = self.entries.get_mut(&uuid)
            && session.id == session_id
            && session.refresh_generation == generation
            && !session.salvaging
            && !session.pending_close
            && session.button_state != Some(state)
        {
            session.button_state = Some(state);
            true
        } else {
            false
        }
    }

    fn mark_button_stale_if_superseded(
        &mut self,
        uuid: u128,
        session_id: u64,
        generation: u64,
    ) -> bool {
        if let Some(SessionEntry::Open(session)) = self.entries.get_mut(&uuid)
            && session.id == session_id
            && session.refresh_generation != generation
            && !session.salvaging
            && !session.pending_close
        {
            session.button_state = None;
            return !session.refresh_scheduled;
        }
        false
    }

    fn begin_salvage(&mut self, uuid: u128) -> Option<(u64, I, B)> {
        let Some(SessionEntry::Open(session)) = self.entries.get_mut(&uuid) else {
            return None;
        };
        if session.salvaging || session.pending_close {
            return None;
        }
        session.salvaging = true;
        session.refresh_generation = session.refresh_generation.wrapping_add(1);
        Some((
            session.id,
            session.inventory.clone(),
            session.buttons.clone(),
        ))
    }

    fn can_commit_salvage(&self, uuid: u128, session_id: u64) -> bool {
        matches!(
            self.entries.get(&uuid),
            Some(SessionEntry::Open(session))
                if session.id == session_id && session.salvaging && !session.pending_close
        )
    }

    fn finish_salvage(&mut self, uuid: u128, session_id: u64) -> FinishSalvage {
        let state = match self.entries.get_mut(&uuid) {
            Some(SessionEntry::Open(session)) if session.id == session_id => {
                if session.pending_close {
                    Some((true, session.player_left, session.refresh_generation))
                } else {
                    session.salvaging = false;
                    Some((false, false, session.refresh_generation))
                }
            }
            _ => None,
        };
        match state {
            Some((true, player_left, _)) => {
                if let Some(SessionEntry::Open(session)) = self.entries.remove(&uuid) {
                    self.queue_pending_return(uuid, session.inventory);
                    FinishSalvage::Closed { player_left }
                } else {
                    FinishSalvage::Missing
                }
            }
            Some((false, _, generation)) => FinishSalvage::Open { generation },
            None => FinishSalvage::Missing,
        }
    }
}

/// Tracks players who currently have a salvage window open.
pub(crate) struct SalvageSessions {
    config: Arc<SalvageConfig>,
    active_count: AtomicUsize,
    pending_return_count: AtomicUsize,
    open: Mutex<SessionTable<Arc<Inventory>, Arc<ButtonTemplates>>>,
}

impl SalvageSessions {
    pub(crate) fn new(config: Arc<SalvageConfig>) -> Self {
        Self {
            config,
            active_count: AtomicUsize::new(0),
            pending_return_count: AtomicUsize::new(0),
            open: Mutex::new(SessionTable::default()),
        }
    }

    /// Lock-free check used as the fast path in high-frequency inventory events.
    pub(crate) fn has_active(&self) -> bool {
        self.active_count.load(Ordering::Relaxed) > 0
    }

    fn has_any_pending_returns(&self) -> bool {
        self.pending_return_count.load(Ordering::Relaxed) > 0
    }

    fn sync_counts(&self, open: &SessionTable<Arc<Inventory>, Arc<ButtonTemplates>>) {
        self.active_count.store(open.len(), Ordering::Relaxed);
        self.pending_return_count
            .store(open.pending_returns.len(), Ordering::Relaxed);
    }

    pub(crate) fn click_state(&self, uuid: u128) -> SessionClickState {
        self.open
            .lock()
            .expect("salvage sessions lock")
            .click_state(uuid)
    }

    fn begin_open(&self, uuid: u128) -> BeginOpen {
        let mut open = self.open.lock().expect("salvage sessions lock");
        let result = open.begin_open(uuid);
        self.sync_counts(&open);
        result
    }

    fn is_opening_active(&self, uuid: u128) -> bool {
        self.open
            .lock()
            .expect("salvage sessions lock")
            .is_opening_active(uuid)
    }

    fn cancel_open(&self, uuid: u128) {
        let mut open = self.open.lock().expect("salvage sessions lock");
        open.cancel_open(uuid);
        self.sync_counts(&open);
    }

    fn queue_pending_return(&self, uuid: u128, inventory: Arc<Inventory>) {
        let mut open = self.open.lock().expect("salvage sessions lock");
        open.queue_pending_return(uuid, inventory);
        self.sync_counts(&open);
    }

    fn finish_open(
        &self,
        uuid: u128,
        inventory: Arc<Inventory>,
        buttons: Arc<ButtonTemplates>,
    ) -> Result<u64, Arc<Inventory>> {
        let mut open = self.open.lock().expect("salvage sessions lock");
        let result = open.finish_open(uuid, inventory, buttons);
        self.sync_counts(&open);
        result
    }

    fn finish_salvage(&self, uuid: u128, session_id: u64) -> FinishSalvage {
        let mut open = self.open.lock().expect("salvage sessions lock");
        let result = open.finish_salvage(uuid, session_id);
        self.sync_counts(&open);
        result
    }

    /// Schedules a deduplicated next-tick update of the salvage button.
    pub(crate) fn schedule_refresh(self: &Arc<Self>, uuid: u128) {
        if !self.has_active() {
            return;
        }
        let should_schedule = self
            .open
            .lock()
            .expect("salvage sessions lock")
            .schedule_refresh(uuid);
        if !should_schedule {
            return;
        }
        let sessions = Arc::clone(self);
        schedule_delayed_task(REFRESH_DELAY_TICKS, move |_server| async move {
            sessions.refresh_button(uuid).await;
        });
    }

    async fn refresh_button(self: &Arc<Self>, uuid: u128) {
        let Some((session_id, generation, inventory, buttons)) = self
            .open
            .lock()
            .expect("salvage sessions lock")
            .take_refresh(uuid)
        else {
            return;
        };
        let state = if has_output_items(&inventory) {
            ButtonState::OutputFull
        } else if let Some(input) = inventory.get_item(INPUT_SLOT as u32) {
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
        } else {
            ButtonState::Invalid
        };
        self.set_button_state(uuid, session_id, generation, &inventory, &buttons, state)
            .await;
    }

    async fn set_button_state(
        self: &Arc<Self>,
        uuid: u128,
        session_id: u64,
        generation: u64,
        inventory: &Inventory,
        buttons: &ButtonTemplates,
        state: ButtonState,
    ) {
        let should_prepare = self
            .open
            .lock()
            .expect("salvage sessions lock")
            .can_apply_button_state(uuid, session_id, generation, state);
        if !should_prepare {
            return;
        }
        let item = buttons.instantiate(state).await;
        let changed = self
            .open
            .lock()
            .expect("salvage sessions lock")
            .update_button_state(uuid, session_id, generation, state);
        if changed {
            inventory
                .set_item(SALVAGE_BUTTON_SLOT as u32, Some(item))
                .await;
            let should_resync = self
                .open
                .lock()
                .expect("salvage sessions lock")
                .mark_button_stale_if_superseded(uuid, session_id, generation);
            if should_resync {
                self.schedule_refresh(uuid);
            }
        }
    }

    /// Evaluates the input slot and outputs base materials + optional enchanted book.
    pub(crate) async fn trigger_salvage(
        self: &Arc<Self>,
        server: &Server,
        player: &Player,
        uuid: u128,
    ) {
        let Some((session_id, inventory, buttons)) = self
            .open
            .lock()
            .expect("salvage sessions lock")
            .begin_salvage(uuid)
        else {
            return;
        };
        let original_entity_id = player.as_entity().get_id();
        let salvage_guard =
            SalvageGuard::new(Arc::clone(self), uuid, session_id, original_entity_id);

        let mut next_button = if has_output_items(&inventory) {
            ButtonState::OutputFull
        } else {
            ButtonState::Invalid
        };

        if !has_output_items(&inventory)
            && let Some(input) = inventory.get_item(INPUT_SLOT as u32)
        {
            match SkillManager::get_child_level_by_uuid(uuid, ChildSkillType::Salvage) {
                Ok(level) => {
                    let check = calculator::plan_salvage(&self.config, &input, level).await;
                    match check {
                        SalvageCheck::Ready(planned) => {
                            let committed = self
                                .execute_salvage(
                                    player, uuid, session_id, &inventory, &input, planned, level,
                                )
                                .await;
                            if committed {
                                next_button = ButtonState::OutputFull;
                            }
                        }
                        other => {
                            next_button = ButtonState::from(&other);
                        }
                    }
                }
                Err(error) => {
                    tracing::error!(%error, "Failed to read salvage level");
                }
            }
        }

        match salvage_guard.finish() {
            FinishSalvage::Closed { player_left } => {
                self.deliver_after_salvage_close(
                    server,
                    player,
                    uuid,
                    original_entity_id,
                    player_left,
                )
                .await;
            }
            FinishSalvage::Open { generation } => {
                self.set_button_state(
                    uuid,
                    session_id,
                    generation,
                    &inventory,
                    &buttons,
                    next_button,
                )
                .await;
            }
            FinishSalvage::Missing => {}
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Salvage commit needs session ownership checks alongside the prepared inputs."
    )]
    async fn execute_salvage(
        &self,
        player: &Player,
        uuid: u128,
        session_id: u64,
        inventory: &Inventory,
        input: &ItemStack,
        planned: calculator::PlannedSalvage,
        level: u32,
    ) -> bool {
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

        let can_commit = self
            .open
            .lock()
            .expect("salvage sessions lock")
            .can_commit_salvage(uuid, session_id);
        if !can_commit {
            return false;
        }
        let mut slots = inventory.get_all_items();
        if slots.len() < CHEST_SIZE
            || slots[INPUT_SLOT].is_none()
            || slots[MATERIAL_OUTPUT_SLOT].is_some()
            || slots[BOOK_OUTPUT_SLOT].is_some()
        {
            return false;
        }

        // Apply all slot updates in one host call so no await separates consuming input from writing outputs.
        slots[INPUT_SLOT] = None;
        slots[MATERIAL_OUTPUT_SLOT] = Some(materials);
        slots[BOOK_OUTPUT_SLOT] = book;
        inventory.set_all_items(slots).await;

        player.get_world().play_custom_sound(
            ANVIL_USE_SOUND,
            SoundCategory::Blocks,
            player.get_position(),
            ANVIL_SOUND_VOLUME,
            ANVIL_SOUND_PITCH,
        );
        true
    }

    /// Returns whether the salvage input slot is currently empty.
    pub(crate) fn has_empty_input_slot(&self, uuid: u128) -> bool {
        let Some(inventory) = self
            .open
            .lock()
            .expect("salvage sessions lock")
            .interactive_inventory(uuid)
        else {
            return false;
        };
        inventory.get_item(INPUT_SLOT as u32).is_none()
    }

    fn close_window(&self, uuid: u128) -> bool {
        let mut open = self.open.lock().expect("salvage sessions lock");
        let closed = open.close_window(uuid);
        self.sync_counts(&open);
        closed
    }

    /// Closes a tracked salvage session from an inventory close event and returns reserved items.
    pub(crate) async fn close_for_player(&self, server: &Server, player: &Player) {
        if self.has_active() && self.close_window(player_uuid(player)) {
            self.deliver_pending_returns(Some(server), player).await;
        }
    }

    /// Cleans up a tracked or opening salvage session when the player disconnects.
    pub(crate) async fn on_player_leave_uuid(&self, player: &Player, uuid: u128) {
        if !self.has_active() && !self.has_any_pending_returns() {
            return;
        }
        let has_returns = {
            let mut open = self.open.lock().expect("salvage sessions lock");
            let closed = open.leave_player(uuid);
            self.sync_counts(&open);
            closed || open.has_pending_returns(uuid)
        };
        if has_returns {
            self.deliver_pending_returns(None, player).await;
        }
    }

    /// Delivers any deferred salvage items retained across a mid-salvage disconnect or cancellation.
    pub(crate) async fn on_player_join_uuid(&self, server: &Server, player: &Player, uuid: u128) {
        if !self.has_any_pending_returns() {
            return;
        }
        let has_returns = self
            .open
            .lock()
            .expect("salvage sessions lock")
            .has_pending_returns(uuid);
        if has_returns {
            self.deliver_pending_returns(Some(server), player).await;
        }
    }

    async fn deliver_after_salvage_close(
        &self,
        server: &Server,
        player: &Player,
        uuid: u128,
        original_entity_id: u32,
        player_left: bool,
    ) {
        if !player_left && is_same_online_player(server, player) {
            self.deliver_pending_returns(Some(server), player).await;
        } else if let Some(online) = server.get_player_by_uuid(to_pumpkin_uuid(uuid))
            && online.as_entity().get_id() != original_entity_id
        {
            self.deliver_pending_returns(Some(server), &online).await;
        }
    }

    async fn deliver_pending_returns(&self, server: Option<&Server>, player: &Player) {
        let uuid = player_uuid(player);
        let acquired = self
            .open
            .lock()
            .expect("salvage sessions lock")
            .begin_return(uuid);
        if !acquired {
            return;
        }
        let _guard = ReturnGuard {
            sessions: self,
            uuid,
        };
        loop {
            let Some(inventory) = self
                .open
                .lock()
                .expect("salvage sessions lock")
                .next_pending_return(uuid)
            else {
                break;
            };
            if !return_reserved_items(server, player, &inventory).await {
                break;
            }
            let mut open = self.open.lock().expect("salvage sessions lock");
            open.complete_pending_return(uuid, |front| Arc::ptr_eq(front, &inventory));
            self.sync_counts(&open);
        }
    }
}

struct ReturnGuard<'a> {
    sessions: &'a SalvageSessions,
    uuid: u128,
}

impl Drop for ReturnGuard<'_> {
    fn drop(&mut self) {
        self.sessions
            .open
            .lock()
            .expect("salvage sessions lock")
            .end_return(self.uuid);
    }
}

struct OpenGuard<'a> {
    sessions: &'a SalvageSessions,
    uuid: u128,
    active: bool,
}

impl<'a> OpenGuard<'a> {
    fn new(sessions: &'a SalvageSessions, uuid: u128) -> Self {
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

struct SalvageGuard {
    sessions: Arc<SalvageSessions>,
    uuid: u128,
    session_id: u64,
    original_entity_id: u32,
    active: bool,
}

impl SalvageGuard {
    fn new(
        sessions: Arc<SalvageSessions>,
        uuid: u128,
        session_id: u64,
        original_entity_id: u32,
    ) -> Self {
        Self {
            sessions,
            uuid,
            session_id,
            original_entity_id,
            active: true,
        }
    }

    fn finish(mut self) -> FinishSalvage {
        self.active = false;
        self.sessions.finish_salvage(self.uuid, self.session_id)
    }
}

impl Drop for SalvageGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        if let FinishSalvage::Closed { player_left } =
            self.sessions.finish_salvage(self.uuid, self.session_id)
        {
            let sessions = Arc::clone(&self.sessions);
            let uuid = to_pumpkin_uuid(self.uuid);
            let original_entity_id = self.original_entity_id;
            schedule_delayed_task(REFRESH_DELAY_TICKS, move |server| async move {
                if let Some(player) = server.get_player_by_uuid(uuid)
                    && (!player_left || player.as_entity().get_id() != original_entity_id)
                {
                    sessions
                        .deliver_pending_returns(Some(&server), &player)
                        .await;
                }
            });
        }
    }
}

/// Classifies a click in an open salvage window in O(1) without host calls.
pub(crate) fn classify_click(raw_slot: i16, click_type: ClickType) -> ClickAction {
    if raw_slot < 0 {
        return ClickAction::Allow;
    }
    let slot = raw_slot as usize;
    if slot == INPUT_SLOT {
        if click_type == ClickType::DoubleClick {
            ClickAction::Cancel
        } else {
            ClickAction::AllowAndRefresh
        }
    } else if slot == SALVAGE_BUTTON_SLOT {
        if matches!(
            click_type,
            ClickType::Left | ClickType::Right | ClickType::ShiftLeft | ClickType::ShiftRight
        ) {
            ClickAction::TriggerSalvage
        } else {
            ClickAction::Cancel
        }
    } else if OUTPUT_SLOTS.contains(&slot) {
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

fn is_same_online_player(server: &Server, player: &Player) -> bool {
    server
        .get_player_by_uuid(player.get_id())
        .is_some_and(|online| online.as_entity().get_id() == player.as_entity().get_id())
}

fn has_output_items(window_inventory: &Inventory) -> bool {
    OUTPUT_SLOTS
        .iter()
        .any(|&slot| window_inventory.get_item(slot as u32).is_some())
}

fn has_reserved_items(window_inventory: &Inventory) -> bool {
    RESERVED_SLOTS
        .iter()
        .any(|&slot| window_inventory.get_item(slot as u32).is_some())
}

/// Returns items to storage or drops overflow at the player's feet, leaving undelivered slots pending.
async fn return_reserved_items(
    server: Option<&Server>,
    player: &Player,
    window_inventory: &Inventory,
) -> bool {
    let storage = player.get_inventory().as_inventory();
    let storage_size = storage.get_size();
    let mut next_slot = 0;
    let mut notified = false;

    for &slot in &RESERVED_SLOTS {
        let Some(stack) = window_inventory.get_item(slot as u32) else {
            continue;
        };
        if server.is_some_and(|server| !is_same_online_player(server, player)) {
            return false;
        }
        let empty_slot = if next_slot == 0 {
            storage.first_empty()
        } else if next_slot < storage_size {
            (next_slot..storage_size).find(|&index| storage.get_item(index).is_none())
        } else {
            None
        };
        if let Some(target_slot) = empty_slot {
            storage.set_item(target_slot, Some(stack)).await;
            next_slot = target_slot + 1;
        } else {
            next_slot = storage_size;
            if server.is_none() {
                return false;
            }
            let world = player.get_world();
            let position = player.get_position();
            if world
                .spawn_item_with_uuid(position, stack, uuid::generate(), 0.0, 0.0)
                .await
                .is_none()
            {
                tracing::error!(slot, "Failed to spawn returned salvage item");
                return false;
            }
        }
        window_inventory.set_item(slot as u32, None).await;
        if empty_slot.is_none() && !notified {
            let messages = i18n::for_player(player);
            player
                .send_system_message(TextComponent::text(messages.text(ITEMS_DROPPED_KEY)), false);
            notified = true;
        }
    }
    true
}

enum ItemTemplateBacking {
    Nbt(NbtTree),
    Components(Vec<DataComponentValue>),
}

struct ItemTemplate {
    registry_key: &'static str,
    count: u8,
    backing: ItemTemplateBacking,
}

impl ItemTemplate {
    async fn named(registry_key: &'static str, count: u8, name: &str) -> Self {
        let prototype = ItemStack::new(registry_key, count);
        prototype
            .set_custom_name(Some(TextComponent::text(name)))
            .await;
        let backing = match prototype.to_nbt().await {
            Ok(Some(nbt)) => ItemTemplateBacking::Nbt(nbt),
            Ok(None) => {
                tracing::warn!(
                    item = registry_key,
                    "Salvage item template NBT serialization returned empty; falling back to components"
                );
                ItemTemplateBacking::Components(prototype.get_components().await)
            }
            Err(error) => {
                tracing::warn!(
                    item = registry_key,
                    %error,
                    "Failed to serialize salvage item template to NBT; falling back to components"
                );
                ItemTemplateBacking::Components(prototype.get_components().await)
            }
        };
        Self {
            registry_key,
            count,
            backing,
        }
    }

    async fn instantiate(&self) -> ItemStack {
        match &self.backing {
            ItemTemplateBacking::Nbt(nbt) => {
                if let Some(stack) = ItemStack::from_nbt(nbt) {
                    return stack;
                }
                tracing::error!(
                    item = self.registry_key,
                    "Failed to instantiate salvage item template from cached NBT"
                );
                ItemStack::new(self.registry_key, self.count)
            }
            ItemTemplateBacking::Components(components) => {
                let stack = ItemStack::new(self.registry_key, self.count);
                for component in components {
                    stack
                        .set_component(component.component, component.value.clone())
                        .await;
                }
                stack
            }
        }
    }
}

/// Pre-built small-chest template for the salvage menu.
pub(crate) struct SalvageWindowTemplate {
    screen: Screen,
    title_key: &'static str,
    slots: [Option<Arc<ItemTemplate>>; CHEST_SIZE],
    button_cache: Mutex<HashMap<usize, Arc<ButtonTemplates>>>,
}

impl SalvageWindowTemplate {
    /// Builds the salvage chest window template once, pre-serializing the filler pane's components.
    pub(crate) async fn salvage() -> Self {
        let filler = Arc::new(ItemTemplate::named(GRAY_PANE_KEY, FILLER_COUNT, FILLER_NAME).await);
        Self::from_filler(filler)
    }

    fn from_filler(filler: Arc<ItemTemplate>) -> Self {
        Self {
            screen: Screen::Generic9x3,
            title_key: WINDOW_TITLE_KEY,
            slots: array::from_fn(|slot| {
                (!RESERVED_SLOTS.contains(&slot) && slot != SALVAGE_BUTTON_SLOT)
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
            .expect("salvage button cache lock")
            .get(&key)
            .cloned()
        {
            return cached;
        }
        let built = Arc::new(ButtonTemplates::for_messages(messages).await);
        let mut cache = self.button_cache.lock().expect("salvage button cache lock");
        Arc::clone(cache.entry(key).or_insert(built))
    }

    pub(crate) async fn open(&self, server: &Server, player: &Player, sessions: &SalvageSessions) {
        let uuid = player_uuid(player);
        let has_pending_returns = match sessions.begin_open(uuid) {
            BeginOpen::Busy => return,
            BeginOpen::Started {
                has_pending_returns,
            } => has_pending_returns,
        };
        let mut open_guard = OpenGuard::new(sessions, uuid);
        if has_pending_returns {
            sessions.deliver_pending_returns(Some(server), player).await;
        }
        let messages = i18n::for_player(player);
        let buttons = self.buttons_for(&messages).await;
        let title = TextComponent::text(messages.text(self.title_key));
        let gui = Gui::new(self.screen, title);
        let inventory = Arc::new(gui.get_inventory().await);
        let mut items = Vec::with_capacity(CHEST_SIZE);
        for (slot, item) in self.slots.iter().enumerate() {
            let stack = if slot == SALVAGE_BUTTON_SLOT {
                Some(buttons.instantiate(ButtonState::Invalid).await)
            } else if let Some(item) = item {
                Some(item.instantiate().await)
            } else {
                None
            };
            items.push(stack);
        }
        inventory.set_all_items(items).await;
        if !sessions.is_opening_active(uuid) || !is_same_online_player(server, player) {
            return;
        }
        player.open_gui(gui).await;
        if !is_same_online_player(server, player) || !player.has_open_inventory() {
            sessions.close_window(uuid);
            if has_reserved_items(&inventory) {
                sessions.queue_pending_return(uuid, inventory);
            }
            if is_same_online_player(server, player) {
                sessions.deliver_pending_returns(Some(server), player).await;
            }
            return;
        }
        open_guard.disarm();
        if let Err(closed_inventory) = sessions.finish_open(uuid, inventory, buttons) {
            if !has_reserved_items(&closed_inventory) {
                return;
            }
            sessions.queue_pending_return(uuid, closed_inventory);
            if let Some(online) = server.get_player_by_uuid(player.get_id())
                && online.as_entity().get_id() != player.as_entity().get_id()
            {
                sessions
                    .deliver_pending_returns(Some(server), &online)
                    .await;
            }
        } else if sessions.has_any_pending_returns() {
            sessions.deliver_pending_returns(Some(server), player).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_template() -> (Arc<ItemTemplate>, SalvageWindowTemplate) {
        let filler = Arc::new(ItemTemplate {
            registry_key: GRAY_PANE_KEY,
            count: FILLER_COUNT,
            backing: ItemTemplateBacking::Components(Vec::new()),
        });
        let window = SalvageWindowTemplate::from_filler(Arc::clone(&filler));
        (filler, window)
    }

    #[test]
    fn fills_small_chest_and_reserves_input_button_and_outputs() {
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
    fn classifies_input_button_outputs_filler_and_player_clicks() {
        assert_eq!(classify_click(-999, ClickType::Left), ClickAction::Allow);

        for slot in 0..CHEST_SIZE as i16 {
            let index = slot as usize;
            if index == INPUT_SLOT {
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
            } else if index == SALVAGE_BUTTON_SLOT {
                assert_eq!(
                    classify_click(slot, ClickType::Left),
                    ClickAction::TriggerSalvage
                );
                assert_eq!(
                    classify_click(slot, ClickType::Right),
                    ClickAction::TriggerSalvage
                );
                assert_eq!(
                    classify_click(slot, ClickType::ShiftLeft),
                    ClickAction::TriggerSalvage
                );
                assert_eq!(
                    classify_click(slot, ClickType::ShiftRight),
                    ClickAction::TriggerSalvage
                );
                assert_eq!(
                    classify_click(slot, ClickType::NumberKey),
                    ClickAction::Cancel
                );
            } else if OUTPUT_SLOTS.contains(&index) {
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
                    classify_click(slot, ClickType::Drop),
                    ClickAction::TakeOutput
                );
                assert_eq!(
                    classify_click(slot, ClickType::NumberKey),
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
        assert_eq!(
            classify_click(27, ClickType::ShiftLeft),
            ClickAction::ShiftFromPlayer
        );
        assert_eq!(
            classify_click(27, ClickType::DoubleClick),
            ClickAction::Cancel
        );
    }

    #[test]
    fn serializes_opening_salvaging_and_cleanup_ownership() {
        let mut table = SessionTable::<u32, ()>::default();
        let uuid = 42;

        assert_eq!(
            table.begin_open(uuid),
            BeginOpen::Started {
                has_pending_returns: false
            }
        );
        assert_eq!(table.click_state(uuid), SessionClickState::Busy);
        let id = table.finish_open(uuid, 1, ()).unwrap();
        assert_eq!(table.click_state(uuid), SessionClickState::Interactive);

        let (salvage_id, inv, ()) = table.begin_salvage(uuid).unwrap();
        assert_eq!(salvage_id, id);
        assert_eq!(inv, 1);
        assert_eq!(table.click_state(uuid), SessionClickState::Busy);
        assert!(table.can_commit_salvage(uuid, id));

        assert!(!table.close_window(uuid));
        assert!(!table.can_commit_salvage(uuid, id));
        assert_eq!(
            table.finish_salvage(uuid, id),
            FinishSalvage::Closed { player_left: false }
        );
        assert_eq!(table.click_state(uuid), SessionClickState::None);
        assert!(table.has_pending_returns(uuid));
        assert_eq!(table.next_pending_return(uuid), Some(1));
        table.complete_pending_return(uuid, |&front| front == 1);
        assert!(!table.has_pending_returns(uuid));
    }

    #[test]
    fn rejects_stale_button_state_generations() {
        let mut table = SessionTable::<u32, ()>::default();
        let uuid = 12;

        table.begin_open(uuid);
        let session_id = table.finish_open(uuid, 1, ()).unwrap();
        assert!(table.schedule_refresh(uuid));
        let (_, first_gen, _, ()) = table.take_refresh(uuid).unwrap();

        assert!(table.schedule_refresh(uuid));
        let (_, second_gen, _, ()) = table.take_refresh(uuid).unwrap();
        assert!(second_gen > first_gen);

        assert!(!table.can_apply_button_state(uuid, session_id, first_gen, ButtonState::Ready));
        assert!(!table.update_button_state(uuid, session_id, first_gen, ButtonState::Ready));
        assert!(table.update_button_state(uuid, session_id, second_gen, ButtonState::Ready));
    }
}
