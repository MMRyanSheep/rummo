use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use pumpkin_plugin_api::common::ClickType;
use pumpkin_plugin_api::gui::Gui;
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

const WINDOW_SCREEN: Screen = Screen::Generic9x3;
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

impl ButtonState {
    /// Every state in discriminant order; `state as u32` is its slot in `WindowPrototypes::buttons`.
    const ALL: [Self; 6] = [
        Self::Ready,
        Self::Invalid,
        Self::LevelTooLow,
        Self::DamagedLocked,
        Self::TooDamaged,
        Self::OutputFull,
    ];

    const fn pane_key(self) -> &'static str {
        match self {
            Self::Ready => GREEN_PANE_KEY,
            _ => RED_PANE_KEY,
        }
    }

    const fn text_key(self) -> &'static str {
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

/// Host-side inventories holding the pre-built items of one language, never shown to players.
///
/// `Inventory::get_item` and `get_all_items` return independent copies, so a whole window is
/// stamped out in one host call instead of deserializing NBT for each slot.
struct WindowPrototypes {
    layout: Inventory,
    buttons: Inventory,
}

impl WindowPrototypes {
    async fn for_messages(messages: &Messages) -> Self {
        let buttons = detached_inventory(Screen::Generic9x1).await;
        for state in ButtonState::ALL {
            let item = named_pane(state.pane_key(), messages.text(state.text_key())).await;
            buttons.set_item(state as u32, Some(item)).await;
        }

        let filler = named_pane(GRAY_PANE_KEY, FILLER_NAME).await;
        let layout = detached_inventory(WINDOW_SCREEN).await;
        for slot in (0..CHEST_SIZE).filter(|&slot| is_filler_slot(slot)) {
            let item = filler.with_count(FILLER_COUNT).await;
            layout.set_item(slot as u32, Some(item)).await;
        }
        let prototypes = Self { layout, buttons };
        let button = prototypes.button(ButtonState::Invalid);
        prototypes
            .layout
            .set_item(SALVAGE_BUTTON_SLOT as u32, Some(button))
            .await;
        prototypes
    }

    fn button(&self, state: ButtonState) -> ItemStack {
        self.buttons.get_item(state as u32).unwrap_or_else(|| {
            tracing::error!(?state, "Salvage button prototype is missing");
            ItemStack::new(state.pane_key(), FILLER_COUNT)
        })
    }
}

async fn detached_inventory(screen: Screen) -> Inventory {
    // The inventory handle keeps the slots alive after the GUI is dropped.
    Gui::new(screen, TextComponent::text(""))
        .get_inventory()
        .await
}

async fn named_pane(registry_key: &str, name: &str) -> ItemStack {
    let item = ItemStack::new(registry_key, FILLER_COUNT);
    item.set_custom_name(Some(TextComponent::text(name))).await;
    item
}

fn is_filler_slot(slot: usize) -> bool {
    slot != SALVAGE_BUTTON_SLOT && !RESERVED_SLOTS.contains(&slot)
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
    open: Mutex<SessionTable<Arc<Inventory>, Arc<WindowPrototypes>>>,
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

    fn sync_counts(&self, open: &SessionTable<Arc<Inventory>, Arc<WindowPrototypes>>) {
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
        buttons: Arc<WindowPrototypes>,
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
        buttons: &WindowPrototypes,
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
        let item = buttons.button(state);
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

        let output_full = has_output_items(&inventory);
        let mut next_button = if output_full {
            ButtonState::OutputFull
        } else {
            ButtonState::Invalid
        };

        if !output_full && let Some(input) = inventory.get_item(INPUT_SLOT as u32) {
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
    let mut storage_handle: Option<Inventory> = None;
    let mut storage_full = false;
    let mut notified = false;

    for &slot in &RESERVED_SLOTS {
        let Some(stack) = window_inventory.get_item(slot as u32) else {
            continue;
        };
        if server.is_some_and(|server| !is_same_online_player(server, player)) {
            return false;
        }
        let storage = storage_handle.get_or_insert_with(|| player.get_inventory().as_inventory());
        // The host scans every slot in one call; probing slots from here costs a call and a copy each.
        let empty_slot = if storage_full {
            None
        } else {
            storage.first_empty()
        };
        if let Some(target_slot) = empty_slot {
            storage.set_item(target_slot, Some(stack)).await;
        } else {
            storage_full = true;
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

/// Caches the pre-built salvage menu for each language.
pub(crate) struct SalvageWindowTemplate {
    prototypes: Mutex<FxHashMap<usize, Arc<WindowPrototypes>>>,
}

impl SalvageWindowTemplate {
    /// Creates the cache and pre-builds the server default language.
    pub(crate) async fn salvage() -> Self {
        let template = Self {
            prototypes: Mutex::new(FxHashMap::default()),
        };
        template.prototypes_for(&i18n::server_default()).await;
        template
    }

    async fn prototypes_for(&self, messages: &Arc<Messages>) -> Arc<WindowPrototypes> {
        let key = Arc::as_ptr(messages) as usize;
        if let Some(cached) = self
            .prototypes
            .lock()
            .expect("salvage prototype cache lock")
            .get(&key)
            .cloned()
        {
            return cached;
        }
        let built = Arc::new(WindowPrototypes::for_messages(messages).await);
        let mut cache = self
            .prototypes
            .lock()
            .expect("salvage prototype cache lock");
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
        let prototypes = self.prototypes_for(&messages).await;
        let title = TextComponent::text(messages.text(WINDOW_TITLE_KEY));
        let gui = Gui::new(WINDOW_SCREEN, title);
        let inventory = Arc::new(gui.get_inventory().await);
        inventory
            .set_all_items(prototypes.layout.get_all_items())
            .await;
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
        if let Err(closed_inventory) = sessions.finish_open(uuid, inventory, prototypes) {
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

    #[test]
    fn fills_small_chest_and_reserves_input_button_and_outputs() {
        assert_eq!(WINDOW_SCREEN, Screen::Generic9x3);
        assert_eq!(CHEST_SIZE, 27);

        let non_filler_slots = (0..CHEST_SIZE)
            .filter(|&slot| !is_filler_slot(slot))
            .collect::<Vec<_>>();
        assert_eq!(non_filler_slots, vec![10, 12, 14, 16]);
        for slot in non_filler_slots {
            assert_eq!(slot / CHEST_COLUMNS, 1);
        }
    }

    #[test]
    fn button_states_match_their_prototype_slots() {
        for (slot, state) in ButtonState::ALL.into_iter().enumerate() {
            assert_eq!(state as usize, slot);
        }
        assert!(ButtonState::ALL.len() <= CHEST_COLUMNS);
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

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_salvage_session_table() {
        use std::hint::black_box;
        use std::time::Instant;

        let mut table = SessionTable::<u32, ()>::default();
        for p in 1u128..=300 {
            table.begin_open(p);
            let _ = table.finish_open(p, p as u32, ());
        }

        let click_slots = [
            INPUT_SLOT as i16,
            SALVAGE_BUTTON_SLOT as i16,
            MATERIAL_OUTPUT_SLOT as i16,
            BOOK_OUTPUT_SLOT as i16,
            0,
            27,
        ];
        let click_types = [
            ClickType::Left,
            ClickType::Right,
            ClickType::ShiftLeft,
            ClickType::NumberKey,
        ];

        let t_click = Instant::now();
        let mut interactive = 0usize;
        for i in 0u32..100_000 {
            let p = u128::from((i % 350) + 1);
            if table.click_state(p) == SessionClickState::Interactive {
                let action = classify_click(
                    click_slots[(i as usize) % click_slots.len()],
                    click_types[(i as usize) % click_types.len()],
                );
                if action != ClickAction::Cancel {
                    interactive += 1;
                }
            }
        }
        black_box(interactive);
        let click_elapsed = t_click.elapsed();

        let t_lifecycle = Instant::now();
        let mut completed = 0usize;
        for i in 0u32..3_000 {
            let p = u128::from((i % 300) + 1);
            let _ = table.close_window(p);
            let _ = table.begin_open(p);
            if let Ok(session_id) = table.finish_open(p, i, ()) {
                if table.schedule_refresh(p)
                    && let Some((_, gen_id, _, ())) = table.take_refresh(p)
                {
                    let _ = table.update_button_state(p, session_id, gen_id, ButtonState::Ready);
                }
                if let Some((sid, _, ())) = table.begin_salvage(p) {
                    let _ = table.finish_salvage(p, sid);
                    completed += 1;
                }
            }
        }
        black_box(completed);
        let lifecycle_elapsed = t_lifecycle.elapsed();

        println!(
            "[BENCH] salvage_session_300ccu: 100k_click_state+classify={:?}, 3k_full_lifecycle={:?}",
            click_elapsed, lifecycle_elapsed
        );
    }
}
