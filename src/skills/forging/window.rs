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

use super::recipes;
use super::repair;
use super::{ForgingOperation, classify_operation};
use crate::fast_hash::{FxHashMap, FxHashSet};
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
const ITEMS_DROPPED_KEY: &str = "forging.items_dropped";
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BeginOpen {
    Busy,
    Started { has_pending_returns: bool },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FinishForge {
    Missing,
    Open { generation: u64 },
    Closed { player_left: bool },
}

enum SessionEntry<I, B> {
    Opening {
        leave_requested: bool,
        previous: Option<ForgingSession<I, B>>,
    },
    Open(ForgingSession<I, B>),
}

struct ForgingSession<I, B> {
    id: u64,
    inventory: I,
    buttons: B,
    button_ready: Option<bool>,
    refresh_generation: u64,
    refresh_scheduled: bool,
    forging: bool,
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
            Some(SessionEntry::Open(session)) if session.forging || session.pending_close => {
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
                // A scheduled refresh may have fired while clicks were blocked.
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
            SessionEntry::Open(ForgingSession {
                id,
                inventory,
                buttons,
                button_ready: Some(false),
                refresh_generation: 0,
                refresh_scheduled: false,
                forging: false,
                pending_close: false,
                player_left: false,
            }),
        );
        Ok(id)
    }

    fn close_window(&mut self, uuid: u128) -> bool {
        match self.entries.get_mut(&uuid) {
            Some(SessionEntry::Open(session)) if session.forging => {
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
            Some(SessionEntry::Open(session)) if session.forging => {
                session.player_left = true;
            }
            _ => {}
        }
        self.close_window(uuid)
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
        if session.forging || session.pending_close {
            return None;
        }
        Some((
            session.id,
            session.refresh_generation,
            session.inventory.clone(),
            session.buttons.clone(),
        ))
    }

    fn can_apply_button_ready(
        &self,
        uuid: u128,
        session_id: u64,
        generation: u64,
        ready: bool,
    ) -> bool {
        matches!(
            self.entries.get(&uuid),
            Some(SessionEntry::Open(session))
                if session.id == session_id
                    && session.refresh_generation == generation
                    && !session.forging
                    && !session.pending_close
                    && session.button_ready != Some(ready)
        )
    }

    fn update_button_ready(
        &mut self,
        uuid: u128,
        session_id: u64,
        generation: u64,
        ready: bool,
    ) -> bool {
        if let Some(SessionEntry::Open(session)) = self.entries.get_mut(&uuid)
            && session.id == session_id
            && session.refresh_generation == generation
            && !session.forging
            && !session.pending_close
            && session.button_ready != Some(ready)
        {
            session.button_ready = Some(ready);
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
            && !session.forging
            && !session.pending_close
        {
            session.button_ready = None;
            return !session.refresh_scheduled;
        }
        false
    }

    fn begin_forge(&mut self, uuid: u128) -> Option<(u64, I, B)> {
        let Some(SessionEntry::Open(session)) = self.entries.get_mut(&uuid) else {
            return None;
        };
        if session.forging || session.pending_close {
            return None;
        }
        session.forging = true;
        session.refresh_generation = session.refresh_generation.wrapping_add(1);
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

    fn finish_forge(&mut self, uuid: u128, session_id: u64) -> FinishForge {
        let state = match self.entries.get_mut(&uuid) {
            Some(SessionEntry::Open(session)) if session.id == session_id => {
                if session.pending_close {
                    Some((true, session.player_left, session.refresh_generation))
                } else {
                    session.forging = false;
                    Some((false, false, session.refresh_generation))
                }
            }
            _ => None,
        };
        match state {
            Some((true, player_left, _)) => {
                if let Some(SessionEntry::Open(session)) = self.entries.remove(&uuid) {
                    self.queue_pending_return(uuid, session.inventory);
                    FinishForge::Closed { player_left }
                } else {
                    FinishForge::Missing
                }
            }
            Some((false, _, generation)) => FinishForge::Open { generation },
            None => FinishForge::Missing,
        }
    }
}

/// Tracks players who currently have a forging window open.
#[derive(Default)]
pub(crate) struct ForgingSessions {
    active_count: AtomicUsize,
    pending_return_count: AtomicUsize,
    open: Mutex<SessionTable<Arc<Inventory>, Arc<ButtonTemplates>>>,
}

impl ForgingSessions {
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
            .expect("forging sessions lock")
            .click_state(uuid)
    }

    fn begin_open(&self, uuid: u128) -> BeginOpen {
        let mut open = self.open.lock().expect("forging sessions lock");
        let result = open.begin_open(uuid);
        self.sync_counts(&open);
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
        self.sync_counts(&open);
    }

    fn queue_pending_return(&self, uuid: u128, inventory: Arc<Inventory>) {
        let mut open = self.open.lock().expect("forging sessions lock");
        open.queue_pending_return(uuid, inventory);
        self.sync_counts(&open);
    }

    fn finish_open(
        &self,
        uuid: u128,
        inventory: Arc<Inventory>,
        buttons: Arc<ButtonTemplates>,
    ) -> Result<u64, Arc<Inventory>> {
        let mut open = self.open.lock().expect("forging sessions lock");
        let result = open.finish_open(uuid, inventory, buttons);
        self.sync_counts(&open);
        result
    }

    fn finish_forge(&self, uuid: u128, session_id: u64) -> FinishForge {
        let mut open = self.open.lock().expect("forging sessions lock");
        let result = open.finish_forge(uuid, session_id);
        self.sync_counts(&open);
        result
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

    async fn refresh_button(self: &Arc<Self>, uuid: u128) {
        let Some((session_id, generation, inventory, buttons)) = self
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
        self.set_button_state(
            uuid, session_id, generation, &inventory, &buttons, can_output,
        )
        .await;
    }

    async fn set_button_state(
        self: &Arc<Self>,
        uuid: u128,
        session_id: u64,
        generation: u64,
        inventory: &Inventory,
        buttons: &ButtonTemplates,
        ready: bool,
    ) {
        let should_prepare = self
            .open
            .lock()
            .expect("forging sessions lock")
            .can_apply_button_ready(uuid, session_id, generation, ready);
        if !should_prepare {
            return;
        }
        let item = buttons.instantiate(ready).await;
        let changed = self
            .open
            .lock()
            .expect("forging sessions lock")
            .update_button_ready(uuid, session_id, generation, ready);
        if changed {
            inventory
                .set_item(FORGE_BUTTON_SLOT as u32, Some(item))
                .await;
            let should_resync = self
                .open
                .lock()
                .expect("forging sessions lock")
                .mark_button_stale_if_superseded(uuid, session_id, generation);
            if should_resync {
                self.schedule_refresh(uuid);
            }
        }
    }

    /// Classifies the live input slots and outputs the forged item into `OUTPUT_SLOT`.
    pub(crate) async fn trigger_forge(
        self: &Arc<Self>,
        server: &Server,
        player: &Player,
        uuid: u128,
    ) {
        let Some((session_id, inventory, buttons)) = self
            .open
            .lock()
            .expect("forging sessions lock")
            .begin_forge(uuid)
        else {
            return;
        };
        let original_entity_id = player.as_entity().get_id();
        let forge_guard = ForgeGuard::new(Arc::clone(self), uuid, session_id, original_entity_id);

        if inventory.get_item(OUTPUT_SLOT as u32).is_none()
            && let (Some(first), Some(second)) = (
                inventory.get_item(FIRST_INPUT_SLOT as u32),
                inventory.get_item(SECOND_INPUT_SLOT as u32),
            )
        {
            match SkillManager::get_level_by_uuid(uuid, SkillType::Forging) {
                Ok(level) => {
                    if let Some(operation) = classify_operation(&first, &second, level).await {
                        let (output, remaining_count, experience) = match operation {
                            ForgingOperation::ItemRepair(planned) => {
                                let experience = repair::repair_experience(
                                    planned.material,
                                    planned.plan.restored,
                                );
                                let repaired =
                                    repair::build_repaired_stack(&first, planned.plan.new_damage)
                                        .await;
                                repair::try_upgrade_random_enchantment(&repaired, level).await;
                                let remaining_count =
                                    planned.material_count.saturating_sub(planned.plan.consumed);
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
                        if self
                            .commit_forge_output(
                                uuid,
                                session_id,
                                &inventory,
                                remaining_stack,
                                output,
                            )
                            .await
                        {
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
                        }
                    }
                }
                Err(error) => {
                    tracing::error!(%error, "Failed to read forging level for repair");
                }
            }
        }

        match forge_guard.finish() {
            FinishForge::Closed { player_left } => {
                self.deliver_after_forge_close(
                    server,
                    player,
                    uuid,
                    original_entity_id,
                    player_left,
                )
                .await;
            }
            FinishForge::Open { generation } => {
                self.set_button_state(uuid, session_id, generation, &inventory, &buttons, false)
                    .await;
            }
            FinishForge::Missing => {}
        }
    }

    async fn commit_forge_output(
        &self,
        uuid: u128,
        session_id: u64,
        inventory: &Inventory,
        remaining_second: Option<ItemStack>,
        output: ItemStack,
    ) -> bool {
        let can_commit = self
            .open
            .lock()
            .expect("forging sessions lock")
            .can_commit_forge(uuid, session_id);
        if !can_commit {
            return false;
        }
        let mut slots = inventory.get_all_items();
        if slots.len() < CHEST_SIZE
            || slots[OUTPUT_SLOT].is_some()
            || slots[FIRST_INPUT_SLOT].is_none()
            || slots[SECOND_INPUT_SLOT].is_none()
        {
            return false;
        }

        // Apply all three slot updates in one host call so no await separates consuming inputs from writing output.
        slots[FIRST_INPUT_SLOT] = None;
        slots[SECOND_INPUT_SLOT] = remaining_second;
        slots[OUTPUT_SLOT] = Some(output);
        inventory.set_all_items(slots).await;
        true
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

    fn close_window(&self, uuid: u128) -> bool {
        let mut open = self.open.lock().expect("forging sessions lock");
        let closed = open.close_window(uuid);
        self.sync_counts(&open);
        closed
    }

    /// Closes a tracked forging session from an inventory close event and returns reserved items.
    pub(crate) async fn close_for_player(&self, server: &Server, player: &Player) {
        if self.has_active() && self.close_window(player_uuid(player)) {
            self.deliver_pending_returns(Some(server), player).await;
        }
    }

    /// Cleans up a tracked or opening forging session when the player disconnects.
    pub(crate) async fn on_player_leave_uuid(&self, player: &Player, uuid: u128) {
        if !self.has_active() && !self.has_any_pending_returns() {
            return;
        }
        let has_returns = {
            let mut open = self.open.lock().expect("forging sessions lock");
            let closed = open.leave_player(uuid);
            self.sync_counts(&open);
            closed || open.has_pending_returns(uuid)
        };
        if has_returns {
            self.deliver_pending_returns(None, player).await;
        }
    }

    /// Delivers any deferred forging items retained across a mid-forge disconnect or cancellation.
    pub(crate) async fn on_player_join_uuid(&self, server: &Server, player: &Player, uuid: u128) {
        if !self.has_any_pending_returns() {
            return;
        }
        let has_returns = self
            .open
            .lock()
            .expect("forging sessions lock")
            .has_pending_returns(uuid);
        if has_returns {
            self.deliver_pending_returns(Some(server), player).await;
        }
    }

    async fn deliver_after_forge_close(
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
            .expect("forging sessions lock")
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
                .expect("forging sessions lock")
                .next_pending_return(uuid)
            else {
                break;
            };
            if !return_reserved_items(server, player, &inventory).await {
                break;
            }
            let mut open = self.open.lock().expect("forging sessions lock");
            open.complete_pending_return(uuid, |front| Arc::ptr_eq(front, &inventory));
            self.sync_counts(&open);
        }
    }
}

struct ReturnGuard<'a> {
    sessions: &'a ForgingSessions,
    uuid: u128,
}

impl Drop for ReturnGuard<'_> {
    fn drop(&mut self) {
        self.sessions
            .open
            .lock()
            .expect("forging sessions lock")
            .end_return(self.uuid);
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

struct ForgeGuard {
    sessions: Arc<ForgingSessions>,
    uuid: u128,
    session_id: u64,
    original_entity_id: u32,
    active: bool,
}

impl ForgeGuard {
    fn new(
        sessions: Arc<ForgingSessions>,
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

    fn finish(mut self) -> FinishForge {
        self.active = false;
        self.sessions.finish_forge(self.uuid, self.session_id)
    }
}

impl Drop for ForgeGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        if let FinishForge::Closed { player_left } =
            self.sessions.finish_forge(self.uuid, self.session_id)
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

fn is_same_online_player(server: &Server, player: &Player) -> bool {
    server
        .get_player_by_uuid(player.get_id())
        .is_some_and(|online| online.as_entity().get_id() == player.as_entity().get_id())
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
            // Leave callbacks can still return items to storage, but must not drop them offline.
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
                tracing::error!(slot, "Failed to spawn returned forging item");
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

/// Reusable item template that captures the pre-serialized item NBT once for synchronous instantiation.
pub(crate) struct ItemTemplate {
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
                    "Item template NBT serialization returned empty; falling back to components"
                );
                ItemTemplateBacking::Components(prototype.get_components().await)
            }
            Err(error) => {
                tracing::warn!(
                    item = registry_key,
                    %error,
                    "Failed to serialize item template to NBT; falling back to components"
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
                    "Failed to instantiate item template from cached NBT"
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
        // `Gui::new` enables grabbing and putting items by default in Pumpkin.
        let gui = Gui::new(self.screen, title);
        let inventory = Arc::new(gui.get_inventory().await);
        let mut items = Vec::with_capacity(CHEST_SIZE);
        for (slot, item) in self.slots.iter().enumerate() {
            let stack = if slot == FORGE_BUTTON_SLOT {
                Some(buttons.instantiate(false).await)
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

    fn test_template() -> (Arc<ItemTemplate>, ChestWindowTemplate) {
        let filler = Arc::new(ItemTemplate {
            registry_key: GRAY_PANE_KEY,
            count: FILLER_COUNT,
            backing: ItemTemplateBacking::Components(Vec::new()),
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
        assert_eq!(
            table.begin_open(uuid),
            BeginOpen::Started {
                has_pending_returns: false
            }
        );
        assert_eq!(table.click_state(uuid), SessionClickState::Busy);
        assert_eq!(table.begin_open(uuid), BeginOpen::Busy);
        assert!(!table.close_window(uuid));
        assert!(table.is_opening_active(uuid));

        let first_id = table.finish_open(uuid, 1, ()).unwrap();
        assert_eq!(table.click_state(uuid), SessionClickState::Interactive);

        // Active forge claims exclusive ownership and defers close until finish_forge.
        let (forge_id, forge_inv, ()) = table.begin_forge(uuid).unwrap();
        assert_eq!(forge_id, first_id);
        assert_eq!(forge_inv, 1);
        assert_eq!(table.click_state(uuid), SessionClickState::Busy);
        assert!(table.begin_forge(uuid).is_none());
        assert_eq!(table.begin_open(uuid), BeginOpen::Busy);
        assert!(table.can_commit_forge(uuid, first_id));

        assert!(!table.close_window(uuid));
        assert!(!table.can_commit_forge(uuid, first_id));
        assert_eq!(
            table.finish_forge(uuid, first_id),
            FinishForge::Closed { player_left: false }
        );
        assert_eq!(table.click_state(uuid), SessionClickState::None);
        assert_eq!(table.len(), 0);
        assert!(table.has_pending_returns(uuid));
        assert_eq!(table.next_pending_return(uuid), Some(1));
        table.complete_pending_return(uuid, |&front| front == 1);
        assert!(!table.has_pending_returns(uuid));
    }

    #[test]
    fn aborts_opening_session_when_player_leaves_mid_open() {
        let mut table = SessionTable::<u32, ()>::default();
        let uuid = 7;

        assert_eq!(
            table.begin_open(uuid),
            BeginOpen::Started {
                has_pending_returns: false
            }
        );
        assert!(!table.leave_player(uuid));
        assert!(!table.is_opening_active(uuid));
        assert_eq!(table.finish_open(uuid, 99, ()), Err(99));
        assert_eq!(table.click_state(uuid), SessionClickState::None);
        assert_eq!(table.len(), 0);
    }

    #[test]
    fn retains_pending_return_and_marks_player_left_on_mid_forge_disconnect() {
        let mut table = SessionTable::<u32, ()>::default();
        let uuid = 55;

        assert_eq!(
            table.begin_open(uuid),
            BeginOpen::Started {
                has_pending_returns: false
            }
        );
        let session_id = table.finish_open(uuid, 77, ()).unwrap();
        let (forge_id, _, ()) = table.begin_forge(uuid).unwrap();
        assert_eq!(forge_id, session_id);

        assert!(!table.leave_player(uuid));
        assert!(!table.can_commit_forge(uuid, session_id));
        assert_eq!(
            table.finish_forge(uuid, session_id),
            FinishForge::Closed { player_left: true }
        );
        assert!(table.has_pending_returns(uuid));
        assert!(table.begin_return(uuid));
        assert!(!table.begin_return(uuid));
        assert_eq!(table.next_pending_return(uuid), Some(77));
        // Aborting a return without completion keeps the inventory queued for a later retry.
        table.end_return(uuid);
        assert!(table.has_pending_returns(uuid));
        assert!(table.begin_return(uuid));
        table.complete_pending_return(uuid, |&front| front == 77);
        table.end_return(uuid);
        assert!(!table.has_pending_returns(uuid));
    }

    #[test]
    fn cancelled_replacement_restores_only_a_still_open_window() {
        let mut table = SessionTable::<u32, ()>::default();
        let uuid = 9;
        table.begin_open(uuid);
        let id = table.finish_open(uuid, 10, ()).unwrap();
        assert!(table.schedule_refresh(uuid));
        table.begin_open(uuid);
        assert_eq!(table.click_state(uuid), SessionClickState::Busy);
        assert!(!table.has_pending_returns(uuid));
        assert!(table.take_refresh(uuid).is_none());
        table.cancel_open(uuid);
        assert_eq!(table.interactive_inventory(uuid), Some(10));
        assert!(table.schedule_refresh(uuid));
        assert_eq!(table.take_refresh(uuid).unwrap().0, id);
        assert!(!table.has_pending_returns(uuid));

        table.begin_open(uuid);
        assert!(table.close_window(uuid));
        assert!(!table.close_window(uuid));
        table.cancel_open(uuid);
        assert_eq!(table.click_state(uuid), SessionClickState::None);
        assert_eq!(table.next_pending_return(uuid), Some(10));
        table.complete_pending_return(uuid, |&front| front == 10);
        assert!(!table.has_pending_returns(uuid));

        table.begin_open(uuid);
        table.finish_open(uuid, 20, ()).unwrap();
        table.begin_open(uuid);
        assert!(table.leave_player(uuid));
        assert_eq!(table.finish_open(uuid, 30, ()), Err(30));
        assert_eq!(table.click_state(uuid), SessionClickState::None);
        assert_eq!(table.next_pending_return(uuid), Some(20));
    }

    #[test]
    fn replaces_idle_session_and_rejects_stale_button_updates() {
        let mut table = SessionTable::<u32, ()>::default();
        let uuid = 9;

        assert_eq!(
            table.begin_open(uuid),
            BeginOpen::Started {
                has_pending_returns: false
            }
        );
        let old_id = table.finish_open(uuid, 10, ()).unwrap();

        assert_eq!(
            table.begin_open(uuid),
            BeginOpen::Started {
                has_pending_returns: false
            }
        );
        assert!(!table.has_pending_returns(uuid));
        let new_id = table.finish_open(uuid, 20, ()).unwrap();
        assert_eq!(table.next_pending_return(uuid), Some(10));
        table.complete_pending_return(uuid, |&front| front == 10);

        assert_ne!(old_id, new_id);
        assert!(!table.update_button_ready(uuid, old_id, 0, true));
        assert!(table.update_button_ready(uuid, new_id, 0, true));
        assert!(table.close_window(uuid));
        assert_eq!(table.next_pending_return(uuid), Some(20));
        assert_eq!(table.len(), 0);
    }

    #[test]
    fn rejects_out_of_order_button_refresh_generations() {
        let mut table = SessionTable::<u32, ()>::default();
        let uuid = 12;

        assert_eq!(
            table.begin_open(uuid),
            BeginOpen::Started {
                has_pending_returns: false
            }
        );
        let session_id = table.finish_open(uuid, 1, ()).unwrap();

        assert!(table.schedule_refresh(uuid));
        let (taken_id, first_gen, _, ()) = table.take_refresh(uuid).unwrap();
        assert_eq!(taken_id, session_id);
        assert!(table.can_apply_button_ready(uuid, session_id, first_gen, true));

        // A newer inventory change schedules a new generation while the first refresh is in flight.
        assert!(table.schedule_refresh(uuid));
        // Coalescing another change while already scheduled still bumps the generation.
        assert!(!table.schedule_refresh(uuid));
        let (_, second_gen, _, ()) = table.take_refresh(uuid).unwrap();
        assert!(second_gen > first_gen);

        // The older refresh cannot overwrite the button state.
        assert!(!table.can_apply_button_ready(uuid, session_id, first_gen, true));
        assert!(!table.update_button_ready(uuid, session_id, first_gen, true));

        // The latest refresh can commit.
        assert!(table.update_button_ready(uuid, session_id, second_gen, true));

        // Starting a forge also invalidates any older refresh generation.
        let (forge_id, _, ()) = table.begin_forge(uuid).unwrap();
        assert_eq!(forge_id, session_id);
        let FinishForge::Open {
            generation: forge_gen,
        } = table.finish_forge(uuid, session_id)
        else {
            panic!("expected session to remain open");
        };
        assert!(forge_gen > second_gen);
        assert!(!table.update_button_ready(uuid, session_id, second_gen, false));
        assert!(table.update_button_ready(uuid, session_id, forge_gen, false));
    }

    #[test]
    fn open_guard_releases_opening_slot_on_drop() {
        let sessions = ForgingSessions::default();
        let uuid = 101;
        assert_eq!(
            sessions.begin_open(uuid),
            BeginOpen::Started {
                has_pending_returns: false
            }
        );
        {
            let _guard = OpenGuard::new(&sessions, uuid);
            assert_eq!(sessions.click_state(uuid), SessionClickState::Busy);
            assert!(sessions.has_active());
        }
        assert_eq!(sessions.click_state(uuid), SessionClickState::None);
        assert!(!sessions.has_active());
    }
}
