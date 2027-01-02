use std::fmt::Debug;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use pumpkin_plugin_api::common::ClickType;
use pumpkin_plugin_api::inventory::{
    DisplayItem, DisplayPatch, Gui, Inventory, InventoryView, SlotDisplayPatch, SlotPolicy,
    TransactionError, ViewError,
};
use pumpkin_plugin_api::scheduler::schedule_delayed_task;
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::{ItemStack, Player, Screen};

use crate::fast_hash::FxHashMap;
use crate::i18n::{self, Messages};
use crate::skills::skill_manager::player_uuid;

pub(crate) const CHEST_ROWS: usize = 3;
pub(crate) const CHEST_COLUMNS: usize = 9;
pub(crate) const CHEST_SIZE: usize = CHEST_ROWS * CHEST_COLUMNS;

/// Button ID attached to the window's primary action slot via `SlotPolicy::Button`.
pub(crate) const ACTION_BUTTON_ID: u32 = 1;

pub(crate) const GRAY_PANE_KEY: &str = "minecraft:gray_stained_glass_pane";
pub(crate) const GREEN_PANE_KEY: &str = "minecraft:green_stained_glass_pane";
pub(crate) const RED_PANE_KEY: &str = "minecraft:red_stained_glass_pane";
pub(crate) const ANVIL_USE_SOUND: &str = "minecraft:block.anvil.use";
pub(crate) const ANVIL_SOUND_VOLUME: f32 = 1.0;
pub(crate) const ANVIL_SOUND_PITCH: f32 = 1.0;

const FILLER_COUNT: u8 = 1;
const FILLER_NAME: &str = " ";
const RETRY_REFRESH_DELAY_TICKS: u64 = 1;

/// Static slot layout and localization metadata for a plugin-managed chest menu.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ChestWindowLayout {
    pub(crate) screen: Screen,
    pub(crate) size: usize,
    pub(crate) input_slots: &'static [usize],
    pub(crate) action_button_slot: usize,
    pub(crate) output_slots: &'static [usize],
    pub(crate) title_key: &'static str,
    pub(crate) name: &'static str,
}

impl ChestWindowLayout {
    pub(crate) fn is_filler_slot(&self, slot: usize) -> bool {
        slot < self.size
            && slot != self.action_button_slot
            && !self.input_slots.contains(&slot)
            && !self.output_slots.contains(&slot)
    }

    pub(crate) fn is_monitored_slot(&self, slot: u32) -> bool {
        let index = slot as usize;
        self.input_slots.contains(&index) || self.output_slots.contains(&index)
    }
}

/// Finite set of display states for a window's primary action button.
pub(crate) trait ButtonSpec: Copy + Eq + Debug + Send + Sync + 'static {
    const ALL: &'static [Self];
    const INITIAL: Self;

    fn slot_index(self) -> u32;
    fn pane_key(self) -> &'static str;
    fn text_key(self) -> &'static str;
}

/// Outcome of executing a window's primary button action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ActionOutcome<B> {
    /// Action finished cleanly; update the button to `next_button`.
    /// When `committed` is true, always push a display patch so client slots resync.
    Done { next_button: B, committed: bool },
    /// Atomic transaction hit `Busy` or `Mismatch`; discard without consuming inputs and refresh.
    RetryRefresh,
    /// The view closed or the player disconnected while the action was running.
    Closed,
}

/// Maps an inventory transaction failure from `SlotEditBatch::commit` to an [`ActionOutcome`].
pub(crate) fn outcome_from_transaction_error<B>(
    context: &str,
    error: TransactionError,
) -> ActionOutcome<B> {
    match error {
        TransactionError::Busy | TransactionError::Mismatch => ActionOutcome::RetryRefresh,
        TransactionError::ViewClosed | TransactionError::Disconnected => ActionOutcome::Closed,
        other => {
            tracing::error!(window = context, ?other, "Window transaction failed");
            ActionOutcome::RetryRefresh
        }
    }
}

/// Business logic plugged into [`ChestWindow`].
#[allow(
    async_fn_in_trait,
    reason = "single-threaded wasm32-wasip3 plugin futures are intentionally not Send"
)]
pub(crate) trait ChestWindowHandler: Send + Sync + 'static {
    type Button: ButtonSpec;

    const LAYOUT: ChestWindowLayout;

    /// Evaluates the live top inventory and returns the button state to display.
    async fn evaluate_button(&self, uuid: u128, inventory: &Inventory) -> Self::Button;

    /// Executes the window action using atomic `SlotEditBatch` transactions against `inventory`.
    async fn execute_action(
        &self,
        player: &Player,
        uuid: u128,
        inventory: &Inventory,
    ) -> ActionOutcome<Self::Button>;
}

/// Returns whether a click type on the action button should trigger the window action.
pub(crate) const fn is_trigger_click(click_type: ClickType) -> bool {
    matches!(
        click_type,
        ClickType::Left | ClickType::Right | ClickType::ShiftLeft | ClickType::ShiftRight
    )
}

/// Host-side standalone inventories holding pre-built layout and button stacks for one locale.
struct WindowPrototypes<B: ButtonSpec> {
    layout: Inventory,
    buttons: Inventory,
    _button: PhantomData<B>,
}

impl<B: ButtonSpec> WindowPrototypes<B> {
    async fn for_messages(layout_spec: ChestWindowLayout, messages: &Messages) -> Self {
        let buttons = standalone_inventory(B::ALL.len().max(1) as u32, Screen::Generic9x1).await;
        for &state in B::ALL {
            let item = named_pane(state.pane_key(), messages.text(state.text_key())).await;
            buttons.set_item(state.slot_index(), Some(item)).await;
        }

        let filler = named_pane(GRAY_PANE_KEY, FILLER_NAME).await;
        let layout = standalone_inventory(layout_spec.size as u32, layout_spec.screen).await;
        for slot in (0..layout_spec.size).filter(|&slot| layout_spec.is_filler_slot(slot)) {
            let item = filler.with_count(FILLER_COUNT).await;
            layout.set_item(slot as u32, Some(item)).await;
        }

        let prototypes = Self {
            layout,
            buttons,
            _button: PhantomData,
        };
        let initial_button = prototypes.button(B::INITIAL);
        prototypes
            .layout
            .set_item(layout_spec.action_button_slot as u32, Some(initial_button))
            .await;
        prototypes
    }

    fn button(&self, state: B) -> ItemStack {
        self.buttons
            .get_item(state.slot_index())
            .unwrap_or_else(|| {
                tracing::error!(?state, "Window button prototype is missing");
                ItemStack::new(state.pane_key(), FILLER_COUNT)
            })
    }
}

async fn standalone_inventory(size: u32, fallback_screen: Screen) -> Inventory {
    if let Some(inventory) = Inventory::create(size) {
        return inventory;
    }
    Gui::new(fallback_screen, TextComponent::text(""))
        .get_inventory()
        .await
}

async fn named_pane(registry_key: &str, name: &str) -> ItemStack {
    let item = ItemStack::new(registry_key, FILLER_COUNT);
    item.set_custom_name(Some(TextComponent::text(name))).await;
    item
}

struct ActiveView<V, P, B> {
    gui_id: u64,
    player_uuid: u128,
    view: V,
    prototypes: P,
    button_state: Option<B>,
    refresh_generation: u64,
    busy: bool,
    refresh_scheduled: bool,
    refresh_after_action: bool,
}

/// Pure in-memory registry of active views keyed by Pumpkin's `view_id`.
///
/// Pumpkin's host handles slot permissions, item returns on close/disconnect/replacement,
/// and atomic slot transactions, so this table only tracks active views for button refreshes,
/// action serialization, and level-up notifications.
struct ViewRegistry<V, P, B> {
    by_view: FxHashMap<u64, ActiveView<V, P, B>>,
    by_player: FxHashMap<u128, u64>,
}

impl<V, P, B> Default for ViewRegistry<V, P, B> {
    fn default() -> Self {
        Self {
            by_view: FxHashMap::default(),
            by_player: FxHashMap::default(),
        }
    }
}

impl<V: Clone, P: Clone, B: Copy + Eq> ViewRegistry<V, P, B> {
    fn len(&self) -> usize {
        self.by_view.len()
    }

    fn register(
        &mut self,
        view_id: u64,
        gui_id: u64,
        player_uuid: u128,
        view: V,
        prototypes: P,
        initial_button: B,
    ) {
        if let Some(previous_view_id) = self.by_player.insert(player_uuid, view_id)
            && previous_view_id != view_id
        {
            self.by_view.remove(&previous_view_id);
        }
        self.by_view.insert(
            view_id,
            ActiveView {
                gui_id,
                player_uuid,
                view,
                prototypes,
                button_state: Some(initial_button),
                refresh_generation: 0,
                busy: false,
                refresh_scheduled: false,
                refresh_after_action: false,
            },
        );
    }

    fn remove_view(&mut self, view_id: u64) -> bool {
        let Some(entry) = self.by_view.remove(&view_id) else {
            return false;
        };
        if self.by_player.get(&entry.player_uuid) == Some(&view_id) {
            self.by_player.remove(&entry.player_uuid);
        }
        true
    }

    fn remove_player(&mut self, player_uuid: u128) -> bool {
        let Some(view_id) = self.by_player.remove(&player_uuid) else {
            return false;
        };
        self.by_view.remove(&view_id);
        true
    }

    fn owns_view(&self, view_id: u64, gui_id: Option<u64>) -> bool {
        self.by_view
            .get(&view_id)
            .is_some_and(|entry| gui_id.is_none_or(|id| entry.gui_id == id))
    }

    fn is_busy(&self, view_id: u64) -> bool {
        self.by_view.get(&view_id).is_some_and(|entry| entry.busy)
    }

    fn begin_action(&mut self, view_id: u64) -> Option<(u128, V)> {
        let entry = self.by_view.get_mut(&view_id)?;
        if entry.busy {
            return None;
        }
        entry.busy = true;
        entry.refresh_generation = entry.refresh_generation.wrapping_add(1);
        Some((entry.player_uuid, entry.view.clone()))
    }

    fn finish_action(&mut self, view_id: u64) -> Option<(u64, V, P, bool)> {
        let entry = self.by_view.get_mut(&view_id)?;
        entry.busy = false;
        let needs_refresh = std::mem::take(&mut entry.refresh_after_action);
        Some((
            entry.refresh_generation,
            entry.view.clone(),
            entry.prototypes.clone(),
            needs_refresh,
        ))
    }

    fn begin_refresh(&mut self, view_id: u64) -> Option<(u64, u128, V, P)> {
        let entry = self.by_view.get_mut(&view_id)?;
        entry.refresh_scheduled = false;
        if entry.busy {
            entry.refresh_after_action = true;
            return None;
        }
        entry.refresh_generation = entry.refresh_generation.wrapping_add(1);
        Some((
            entry.refresh_generation,
            entry.player_uuid,
            entry.view.clone(),
            entry.prototypes.clone(),
        ))
    }

    fn schedule_view_refresh(&mut self, view_id: u64) -> bool {
        let Some(entry) = self.by_view.get_mut(&view_id) else {
            return false;
        };
        if entry.refresh_scheduled {
            return false;
        }
        entry.refresh_scheduled = true;
        true
    }

    fn schedule_player_refresh(&mut self, player_uuid: u128) -> Option<u64> {
        let &view_id = self.by_player.get(&player_uuid)?;
        self.schedule_view_refresh(view_id).then_some(view_id)
    }

    fn can_apply_button(&self, view_id: u64, generation: u64, state: B, force: bool) -> bool {
        self.by_view.get(&view_id).is_some_and(|entry| {
            entry.refresh_generation == generation
                && !entry.busy
                && (force || entry.button_state != Some(state))
        })
    }

    fn commit_button(&mut self, view_id: u64, generation: u64, state: B, force: bool) -> bool {
        let Some(entry) = self.by_view.get_mut(&view_id) else {
            return false;
        };
        if entry.refresh_generation == generation
            && !entry.busy
            && (force || entry.button_state != Some(state))
        {
            entry.button_state = Some(state);
            true
        } else {
            false
        }
    }

    fn invalidate_button(&mut self, view_id: u64) {
        if let Some(entry) = self.by_view.get_mut(&view_id) {
            entry.button_state = None;
        }
    }

    fn mark_button_stale_if_superseded(&mut self, view_id: u64, generation: u64) -> bool {
        let Some(entry) = self.by_view.get_mut(&view_id) else {
            return false;
        };
        if entry.refresh_generation != generation && !entry.busy {
            entry.button_state = None;
            return !entry.refresh_scheduled;
        }
        false
    }
}

type PrototypeRef<B> = Arc<WindowPrototypes<B>>;
type LiveViewRegistry<B> = ViewRegistry<Arc<InventoryView>, PrototypeRef<B>, B>;
type FinishedAction<B> = (u64, Arc<InventoryView>, PrototypeRef<B>, bool);

/// Unified container window service backed by Pumpkin v0.3 `SlotPolicy`, `InventoryView`,
/// `InventoryContentsChangeEvent`, and `SlotEditBatch`.
pub(crate) struct ChestWindow<H: ChestWindowHandler> {
    handler: H,
    active_count: AtomicUsize,
    prototypes: Mutex<FxHashMap<usize, PrototypeRef<H::Button>>>,
    views: Mutex<LiveViewRegistry<H::Button>>,
}

impl<H: ChestWindowHandler> ChestWindow<H> {
    /// Creates the window service and pre-builds prototypes for the server's default locale.
    pub(crate) async fn new(handler: H) -> Self {
        let window = Self {
            handler,
            active_count: AtomicUsize::new(0),
            prototypes: Mutex::new(FxHashMap::default()),
            views: Mutex::new(ViewRegistry::default()),
        };
        window.prototypes_for(&i18n::server_default()).await;
        window
    }

    /// Lock-free check used as the fast path in high-frequency inventory events.
    pub(crate) fn has_active(&self) -> bool {
        self.active_count.load(Ordering::Relaxed) > 0
    }

    /// Returns whether `view_id` (optionally matched against `gui_id`) belongs to this window.
    pub(crate) fn owns_view(&self, view_id: u64, gui_id: Option<u64>) -> bool {
        self.has_active()
            && self
                .views
                .lock()
                .expect("chest window views lock")
                .owns_view(view_id, gui_id)
    }

    /// Returns whether an async button action is currently running on `view_id`.
    pub(crate) fn is_view_busy(&self, view_id: u64) -> bool {
        self.views
            .lock()
            .expect("chest window views lock")
            .is_busy(view_id)
    }

    /// Removes a closed view from tracking; Pumpkin's `ReturnSlot` already returned its items.
    pub(crate) fn on_view_closed(&self, view_id: u64) {
        if !self.has_active() {
            return;
        }
        let mut views = self.views.lock().expect("chest window views lock");
        if views.remove_view(view_id) {
            self.active_count.store(views.len(), Ordering::Relaxed);
        }
    }

    /// Removes any tracked view for a disconnecting player as a safety net.
    pub(crate) fn on_player_leave(&self, uuid: u128) {
        if !self.has_active() {
            return;
        }
        let mut views = self.views.lock().expect("chest window views lock");
        if views.remove_player(uuid) {
            self.active_count.store(views.len(), Ordering::Relaxed);
        }
    }

    /// Opens a fresh per-viewer GUI configured with host-enforced slot policies.
    pub(crate) async fn open(&self, player: &Player) {
        let messages = i18n::for_player(player);
        let prototypes = self.prototypes_for(&messages).await;
        let layout = H::LAYOUT;
        let title = TextComponent::text(messages.text(layout.title_key));
        let gui = Gui::new(layout.screen, title);
        gui.lock().await;

        let inventory = gui.get_inventory().await;
        inventory
            .replace_all_items(prototypes.layout.get_all_items())
            .await;

        if !configure_slot_policies(&gui, layout).await {
            tracing::error!(
                window = layout.name,
                "Failed to configure GUI slot policies"
            );
            return;
        }

        let Some(view) = player.try_open_gui(&gui).await else {
            return;
        };
        if !view.is_current() {
            return;
        }

        let view_id = view.id();
        let gui_id = gui.id();
        let uuid = player_uuid(player);
        let mut views = self.views.lock().expect("chest window views lock");
        views.register(
            view_id,
            gui_id,
            uuid,
            Arc::new(view),
            prototypes,
            H::Button::INITIAL,
        );
        self.active_count.store(views.len(), Ordering::Relaxed);
    }

    /// Refreshes the action button when a monitored slot changed in an `InventoryContentsChangeEvent`.
    pub(crate) async fn on_contents_changed(self: &Arc<Self>, view_id: u64, slots: &[u32]) {
        if !slots.iter().any(|&slot| H::LAYOUT.is_monitored_slot(slot)) {
            return;
        }
        self.refresh_view(view_id).await;
    }

    /// Schedules a next-tick button refresh for a player's active window (used by sync callbacks).
    pub(crate) fn schedule_refresh_player(self: &Arc<Self>, uuid: u128) {
        if !self.has_active() {
            return;
        }
        let view_id = self
            .views
            .lock()
            .expect("chest window views lock")
            .schedule_player_refresh(uuid);
        if let Some(view_id) = view_id {
            self.spawn_delayed_refresh(view_id);
        }
    }

    fn schedule_refresh_view(self: &Arc<Self>, view_id: u64) {
        let should_schedule = self
            .views
            .lock()
            .expect("chest window views lock")
            .schedule_view_refresh(view_id);
        if should_schedule {
            self.spawn_delayed_refresh(view_id);
        }
    }

    fn spawn_delayed_refresh(self: &Arc<Self>, view_id: u64) {
        let window = Arc::clone(self);
        schedule_delayed_task(RETRY_REFRESH_DELAY_TICKS, move |_server| async move {
            window.refresh_view(view_id).await;
        });
    }

    async fn refresh_view(self: &Arc<Self>, view_id: u64) {
        let Some((generation, uuid, view, prototypes)) = self
            .views
            .lock()
            .expect("chest window views lock")
            .begin_refresh(view_id)
        else {
            return;
        };
        let Some(inventory) = view.top() else {
            if !view.is_current() {
                self.on_view_closed(view_id);
            } else {
                self.schedule_refresh_view(view_id);
            }
            return;
        };
        let state = self.handler.evaluate_button(uuid, &inventory).await;
        self.apply_button_state(view_id, generation, &view, &prototypes, state, false)
            .await;
    }

    /// Executes the window's primary action when the player clicks the action button.
    pub(crate) async fn trigger_action(self: &Arc<Self>, view_id: u64, player: &Player) {
        let Some((uuid, view)) = self
            .views
            .lock()
            .expect("chest window views lock")
            .begin_action(view_id)
        else {
            return;
        };
        let guard = ActionGuard::new(Arc::clone(self), view_id);

        let Some(inventory) = view.top() else {
            guard.finish();
            if !view.is_current() {
                self.on_view_closed(view_id);
            } else {
                self.schedule_refresh_view(view_id);
            }
            return;
        };

        let outcome = self.handler.execute_action(player, uuid, &inventory).await;
        let finished = guard.finish();

        match outcome {
            ActionOutcome::Done {
                next_button,
                committed,
            } => {
                if let Some((generation, view, prototypes, needs_refresh)) = finished {
                    self.apply_button_state(
                        view_id,
                        generation,
                        &view,
                        &prototypes,
                        next_button,
                        committed,
                    )
                    .await;
                    if needs_refresh {
                        self.schedule_refresh_view(view_id);
                    }
                }
            }
            ActionOutcome::RetryRefresh => {
                if finished.is_some() {
                    self.schedule_refresh_view(view_id);
                }
            }
            ActionOutcome::Closed => {
                self.on_view_closed(view_id);
            }
        }
    }

    async fn apply_button_state(
        self: &Arc<Self>,
        view_id: u64,
        generation: u64,
        view: &InventoryView,
        prototypes: &WindowPrototypes<H::Button>,
        state: H::Button,
        force: bool,
    ) {
        let should_prepare = self
            .views
            .lock()
            .expect("chest window views lock")
            .can_apply_button(view_id, generation, state, force);
        if !should_prepare {
            return;
        }
        // Keep the host call outside the mutex critical section.
        let item = prototypes.button(state);
        let committed = self
            .views
            .lock()
            .expect("chest window views lock")
            .commit_button(view_id, generation, state, force);
        if !committed {
            return;
        }

        let patch = vec![SlotDisplayPatch {
            slot: H::LAYOUT.action_button_slot as u32,
            patch: DisplayPatch::Show(DisplayItem {
                item: Some(item),
                button: Some(ACTION_BUTTON_ID),
            }),
        }];
        match view.patch_display(patch).await {
            Ok(()) => {
                let should_resync = self
                    .views
                    .lock()
                    .expect("chest window views lock")
                    .mark_button_stale_if_superseded(view_id, generation);
                if should_resync {
                    self.schedule_refresh_view(view_id);
                }
            }
            Err(ViewError::Closed) => {
                self.on_view_closed(view_id);
            }
            Err(ViewError::Busy) => {
                self.views
                    .lock()
                    .expect("chest window views lock")
                    .invalidate_button(view_id);
                self.schedule_refresh_view(view_id);
            }
            Err(error) => {
                tracing::error!(
                    window = H::LAYOUT.name,
                    ?error,
                    "Failed to patch window action button"
                );
                self.views
                    .lock()
                    .expect("chest window views lock")
                    .invalidate_button(view_id);
            }
        }
    }

    async fn prototypes_for(&self, messages: &Arc<Messages>) -> Arc<WindowPrototypes<H::Button>> {
        let key = Arc::as_ptr(messages) as usize;
        if let Some(cached) = self
            .prototypes
            .lock()
            .expect("chest window prototype cache lock")
            .get(&key)
            .cloned()
        {
            return cached;
        }
        let built = Arc::new(WindowPrototypes::for_messages(H::LAYOUT, messages).await);
        let mut cache = self
            .prototypes
            .lock()
            .expect("chest window prototype cache lock");
        Arc::clone(cache.entry(key).or_insert(built))
    }
}

async fn configure_slot_policies(gui: &Gui, layout: ChestWindowLayout) -> bool {
    if !gui
        .set_slot_policy(
            layout.action_button_slot as u32,
            SlotPolicy::Button(ACTION_BUTTON_ID),
        )
        .await
    {
        return false;
    }
    for &slot in layout.input_slots {
        if !gui.return_slot(slot as u32, true).await {
            return false;
        }
    }
    for &slot in layout.output_slots {
        if !gui.return_slot(slot as u32, false).await {
            return false;
        }
    }
    true
}

struct ActionGuard<H: ChestWindowHandler> {
    window: Arc<ChestWindow<H>>,
    view_id: u64,
    active: bool,
}

impl<H: ChestWindowHandler> ActionGuard<H> {
    fn new(window: Arc<ChestWindow<H>>, view_id: u64) -> Self {
        Self {
            window,
            view_id,
            active: true,
        }
    }

    fn finish(mut self) -> Option<FinishedAction<H::Button>> {
        self.active = false;
        self.window
            .views
            .lock()
            .expect("chest window views lock")
            .finish_action(self.view_id)
    }
}

impl<H: ChestWindowHandler> Drop for ActionGuard<H> {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let restored = self
            .window
            .views
            .lock()
            .expect("chest window views lock")
            .finish_action(self.view_id)
            .is_some();
        if restored {
            self.window.schedule_refresh_view(self.view_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_replaces_and_cleans_up_views_without_clobbering_new_window() {
        let mut registry = ViewRegistry::<u32, (), bool>::default();
        let player = 42;

        registry.register(10, 100, player, 1, (), false);
        assert_eq!(registry.len(), 1);
        assert!(registry.owns_view(10, Some(100)));
        assert!(!registry.owns_view(10, Some(999)));

        // Opening a replacement view evicts the stale one and maps the player to the new view.
        registry.register(11, 101, player, 2, (), false);
        assert_eq!(registry.len(), 1);
        assert!(!registry.owns_view(10, Some(100)));
        assert!(registry.owns_view(11, Some(101)));

        // A delayed close for the old view must not affect the new view.
        assert!(!registry.remove_view(10));
        assert!(registry.owns_view(11, Some(101)));
        assert_eq!(registry.schedule_player_refresh(player), Some(11));

        assert!(registry.remove_view(11));
        assert_eq!(registry.len(), 0);
        assert_eq!(registry.schedule_player_refresh(player), None);
    }

    #[test]
    fn serializes_actions_and_rejects_stale_refresh_generations() {
        let mut registry = ViewRegistry::<u32, (), bool>::default();
        let player = 7;
        registry.register(1, 10, player, 1, (), false);

        let (gen1, _, _, ()) = registry.begin_refresh(1).unwrap();
        let (gen2, _, _, ()) = registry.begin_refresh(1).unwrap();
        assert!(gen2 > gen1);

        assert!(!registry.can_apply_button(1, gen1, true, false));
        assert!(!registry.commit_button(1, gen1, true, false));
        assert!(registry.commit_button(1, gen2, true, false));
        // Duplicate state is skipped unless forced.
        assert!(!registry.can_apply_button(1, gen2, true, false));
        assert!(registry.can_apply_button(1, gen2, true, true));

        // Action marks the view busy and defers overlapping refreshes until completion.
        assert!(registry.begin_action(1).is_some());
        assert!(registry.is_busy(1));
        assert!(registry.begin_action(1).is_none());
        assert!(registry.begin_refresh(1).is_none());

        let (action_gen, _, (), needs_refresh) = registry.finish_action(1).unwrap();
        assert!(!registry.is_busy(1));
        assert!(needs_refresh);
        assert!(action_gen > gen2);
        assert!(!registry.commit_button(1, gen2, false, false));
        assert!(registry.commit_button(1, action_gen, false, false));
    }

    #[test]
    fn superseded_button_patch_requests_resync_once() {
        let mut registry = ViewRegistry::<u32, (), bool>::default();
        registry.register(5, 50, 99, 1, (), false);

        let (gen1, _, _, ()) = registry.begin_refresh(5).unwrap();
        assert!(registry.commit_button(5, gen1, true, false));

        // Another refresh bumps the generation before the patch finishes.
        let (gen2, _, _, ()) = registry.begin_refresh(5).unwrap();
        assert!(gen2 > gen1);
        assert!(registry.mark_button_stale_if_superseded(5, gen1));

        // Scheduling deduplicates follow-up refreshes until begin_refresh clears the flag.
        assert!(registry.schedule_view_refresh(5));
        assert!(!registry.schedule_view_refresh(5));
        assert!(!registry.mark_button_stale_if_superseded(5, gen1));
    }

    #[test]
    fn player_leave_removes_active_view() {
        let mut registry = ViewRegistry::<u32, (), bool>::default();
        registry.register(8, 80, 123, 1, (), false);
        assert!(registry.remove_player(123));
        assert!(!registry.remove_player(123));
        assert_eq!(registry.len(), 0);
    }

    #[test]
    fn trigger_click_matches_only_primary_and_shift_clicks() {
        assert!(is_trigger_click(ClickType::Left));
        assert!(is_trigger_click(ClickType::Right));
        assert!(is_trigger_click(ClickType::ShiftLeft));
        assert!(is_trigger_click(ClickType::ShiftRight));
        assert!(!is_trigger_click(ClickType::NumberKey));
        assert!(!is_trigger_click(ClickType::Drop));
        assert!(!is_trigger_click(ClickType::ControlDrop));
        assert!(!is_trigger_click(ClickType::DoubleClick));
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_view_registry() {
        use std::hint::black_box;
        use std::time::Instant;

        let mut registry = ViewRegistry::<u32, (), bool>::default();
        for p in 1u128..=300 {
            let vid = p as u64;
            registry.register(vid, vid + 1000, p, vid as u32, (), false);
        }

        let t_lookup = Instant::now();
        let mut hits = 0usize;
        for i in 0u64..100_000 {
            let vid = (i % 350) + 1;
            if registry.owns_view(vid, Some(vid + 1000)) && !registry.is_busy(vid) {
                hits += 1;
            }
        }
        black_box(hits);
        let lookup_elapsed = t_lookup.elapsed();

        let t_lifecycle = Instant::now();
        let mut completed = 0usize;
        for i in 0u64..3_000 {
            let p = u128::from((i % 300) + 1);
            let vid = 10_000 + i;
            registry.register(vid, vid + 1000, p, i as u32, (), false);
            if let Some((gen_id, _, _, ())) = registry.begin_refresh(vid) {
                let _ = registry.commit_button(vid, gen_id, true, false);
            }
            if registry.begin_action(vid).is_some() {
                let _ = registry.finish_action(vid);
                completed += 1;
            }
            let _ = registry.remove_view(vid);
        }
        black_box(completed);
        let lifecycle_elapsed = t_lifecycle.elapsed();

        println!(
            "[BENCH] view_registry_300ccu: 100k_lookup={lookup_elapsed:?}, 3k_lifecycle={lifecycle_elapsed:?}"
        );
    }
}
