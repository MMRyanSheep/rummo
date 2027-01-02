use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use pumpkin_plugin_api::Player;
use pumpkin_plugin_api::text::TextComponent;

use super::ability_definition::AbilityDefinition;
use super::ability_lifecycle_service::AbilityLifecycleService;
use super::ability_manager::{AbilityId, AbilityMask};
use super::ability_registry::AbilityRegistry;
use super::cooldown_manager::CooldownManager;
use super::excavation::giga_drill_breaker::{
    self, activate_giga_drill_breaker, deactivate_giga_drill_breaker,
};
use super::herbalism::green_terra::{activate_green_terra, deactivate_green_terra};
use super::mining::super_breaker::{self, activate_super_breaker, deactivate_super_breaker};
use super::unarmed::berserk::{self, activate_berserk, deactivate_berserk};
use super::woodcutting::tree_feller::{activate_tree_feller, deactivate_tree_feller};
use crate::fast_hash::FxHashMap;
use crate::i18n;
use crate::skills::skill_manager::{SkillManager, player_uuid};

type Uuid = u128;

static ACTIVE_COUNT: AtomicUsize = AtomicUsize::new(0);
pub(super) static ACTIVE_ABILITY_MANAGER: LazyLock<Mutex<ActiveAbilityManager>> =
    LazyLock::new(|| Mutex::new(ActiveAbilityManager::default()));

#[derive(Default)]
pub(crate) struct ActiveAbilityManager {
    expiration_queue: BinaryHeap<Reverse<ExpirationEntry>>,
    timed_active: FxHashMap<Uuid, [Option<Instant>; AbilityId::COUNT]>,
    toggled_abilities: FxHashMap<Uuid, AbilityMask>,
}

pub(crate) struct ExpirationEntry {
    pub expires_at: Instant,
    pub uuid: Uuid,
    pub ability_id: AbilityId,
}

impl ExpirationEntry {
    fn for_activation(
        uuid: Uuid,
        ability_id: AbilityId,
        duration: Duration,
    ) -> Result<Option<Self>, &'static str> {
        if duration.is_zero() {
            return Ok(None);
        }

        let expires_at = Instant::now()
            .checked_add(duration)
            .ok_or("Ability duration is too large")?;
        Ok(Some(Self {
            expires_at,
            uuid,
            ability_id,
        }))
    }
}

impl Ord for ExpirationEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.expires_at.cmp(&other.expires_at)
    }
}

impl PartialOrd for ExpirationEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for ExpirationEntry {
    fn eq(&self, other: &Self) -> bool {
        self.expires_at == other.expires_at
    }
}

impl Eq for ExpirationEntry {}

impl ActiveAbilityManager {
    fn total_active_players(&self) -> usize {
        self.timed_active.len() + self.toggled_abilities.len()
    }

    pub(super) fn sync_active_count(&self) {
        ACTIVE_COUNT.store(self.total_active_players(), AtomicOrdering::Relaxed);
    }

    fn push_timed(&mut self, expiration: ExpirationEntry) {
        let slot = &mut self
            .timed_active
            .entry(expiration.uuid)
            .or_insert([None; AbilityId::COUNT])[expiration.ability_id.index()];
        let updated = match *slot {
            Some(existing) if existing >= expiration.expires_at => existing,
            _ => expiration.expires_at,
        };
        *slot = Some(updated);
        self.expiration_queue.push(Reverse(expiration));
    }

    pub(super) fn next_expiration(&mut self) -> Option<Instant> {
        while let Some(entry) = self.expiration_queue.peek() {
            let current = self
                .timed_active
                .get(&entry.0.uuid)
                .and_then(|slots| slots[entry.0.ability_id.index()]);
            if current.is_some_and(|exp| exp >= entry.0.expires_at) {
                return Some(entry.0.expires_at);
            }
            self.expiration_queue.pop();
        }
        None
    }

    pub(super) fn take_expired(&mut self, now: Instant) -> Vec<ExpirationEntry> {
        let mut expired = Vec::new();
        while self
            .expiration_queue
            .peek()
            .is_some_and(|entry| entry.0.expires_at <= now)
        {
            let Some(Reverse(entry)) = self.expiration_queue.pop() else {
                break;
            };
            let idx = entry.ability_id.index();
            let should_expire = if let Some(slots) = self.timed_active.get_mut(&entry.uuid) {
                if slots[idx].is_some_and(|current| current <= now) {
                    slots[idx] = None;
                    if slots.iter().all(Option::is_none) {
                        self.timed_active.remove(&entry.uuid);
                    }
                    !self.is_toggled(entry.uuid, entry.ability_id)
                } else {
                    false
                }
            } else {
                false
            };
            if should_expire {
                expired.push(entry);
            }
        }
        expired
    }

    fn is_toggled(&self, player_id: Uuid, ability_id: AbilityId) -> bool {
        self.toggled_abilities
            .get(&player_id)
            .is_some_and(|&mask| (mask & ability_id.bit()) != 0)
    }

    fn insert_toggled(&mut self, player_id: Uuid, ability_id: AbilityId) {
        *self.toggled_abilities.entry(player_id).or_insert(0) |= ability_id.bit();
    }

    fn remove_toggled(&mut self, player_id: Uuid, ability_id: AbilityId) -> bool {
        let Some(mask) = self.toggled_abilities.get_mut(&player_id) else {
            return false;
        };
        let bit = ability_id.bit();
        if (*mask & bit) == 0 {
            return false;
        }
        *mask &= !bit;
        if *mask == 0 {
            self.toggled_abilities.remove(&player_id);
        }
        true
    }

    fn take_toggled_for_player(&mut self, player_id: Uuid) -> AbilityMask {
        self.toggled_abilities.remove(&player_id).unwrap_or(0)
    }

    fn remove_timed(&mut self, player_id: Uuid, ability_id: AbilityId, now: Instant) -> bool {
        let Some(slots) = self.timed_active.get_mut(&player_id) else {
            return false;
        };
        let removed = slots[ability_id.index()].take();
        if slots.iter().all(Option::is_none) {
            self.timed_active.remove(&player_id);
        }
        removed.is_some_and(|expires_at| expires_at > now)
    }

    #[inline]
    fn is_active_at(&self, player_id: Uuid, ability_id: AbilityId, now: Instant) -> bool {
        if self.is_toggled(player_id, ability_id) {
            return true;
        }
        self.timed_active
            .get(&player_id)
            .and_then(|slots| slots[ability_id.index()])
            .is_some_and(|expires_at| expires_at > now)
    }

    fn clear_all(&mut self) {
        self.expiration_queue.clear();
        self.timed_active.clear();
        self.toggled_abilities.clear();
    }
}

pub(crate) fn activate(registry: &AbilityRegistry, ability_id: AbilityId, player: &Player) {
    let Some(definition) = registry.get(ability_id) else {
        return;
    };
    let player_id = player_uuid(player);

    // Always allow turning off an active toggled ability, even if the player's level was lowered.
    let was_toggled = {
        let mut manager = ACTIVE_ABILITY_MANAGER
            .lock()
            .expect("active ability manager lock");
        let removed = manager.remove_toggled(player_id, ability_id);
        if removed {
            manager.sync_active_count();
        }
        removed
    };
    if was_toggled {
        deactivate_ability(player, ability_id);
        return;
    }

    let skill_level = match SkillManager::get_level_by_uuid(player_id, definition.parent_skill) {
        Ok(level) => level,
        Err(error) => {
            tracing::error!(
                %error,
                ?ability_id,
                "Failed to read skill level for ability activation"
            );
            return;
        }
    };

    if !definition.is_unlocked(skill_level) {
        show_locked(player, definition);
        return;
    }

    if definition.is_toggle_mode(skill_level) {
        let now = Instant::now();
        let was_timed = {
            let mut manager = ACTIVE_ABILITY_MANAGER
                .lock()
                .expect("active ability manager lock");
            let removed = manager.remove_timed(player_id, ability_id, now);
            manager.sync_active_count();
            removed
        };
        if was_timed {
            deactivate_ability(player, ability_id);
            return;
        }
        if apply_ability(player, ability_id) {
            let mut manager = ACTIVE_ABILITY_MANAGER
                .lock()
                .expect("active ability manager lock");
            manager.insert_toggled(player_id, ability_id);
            manager.sync_active_count();
        }
        return;
    }

    let duration = definition.duration_at_level(skill_level);
    let cooldown = definition.cooldown_at_level(skill_level);
    let expiration = match ExpirationEntry::for_activation(player_id, ability_id, duration) {
        Ok(expiration) => expiration,
        Err(error) => {
            tracing::error!(?ability_id, %error, "Failed to activate ability");
            return;
        }
    };

    if matches!(
        ability_id,
        AbilityId::SuperBreaker | AbilityId::Berserk | AbilityId::GigaDrillBreaker
    ) && player.as_entity().as_living().is_none()
    {
        return;
    }

    match CooldownManager::start_cooldown(player_id, ability_id, cooldown) {
        Ok(None) => {}
        Ok(Some(remaining)) => {
            show_cooldown(player, ability_id, remaining);
            return;
        }
        Err(error) => {
            tracing::error!(?ability_id, %error, "Failed to activate ability");
            return;
        }
    }

    if !apply_ability(player, ability_id) {
        return;
    }

    if let Some(expiration) = expiration {
        {
            let mut manager = ACTIVE_ABILITY_MANAGER
                .lock()
                .expect("active ability manager lock");
            manager.push_timed(expiration);
            manager.sync_active_count();
        }
        AbilityLifecycleService::schedule_next();
    }
}

/// Whether the player's ability is currently toggled on or has not expired yet.
#[inline]
pub(crate) fn is_active(player_id: u128, ability_id: AbilityId) -> bool {
    if ACTIVE_COUNT.load(AtomicOrdering::Relaxed) == 0 {
        return false;
    }
    let now = Instant::now();
    ACTIVE_ABILITY_MANAGER
        .lock()
        .expect("active ability manager lock")
        .is_active_at(player_id, ability_id, now)
}

/// Turns off any toggled abilities held by a disconnecting player and frees their cache entry.
pub(crate) fn on_player_leave_uuid(player: &Player, player_id: u128) {
    if ACTIVE_COUNT.load(AtomicOrdering::Relaxed) == 0 {
        return;
    }
    let toggled_mask = {
        let mut manager = ACTIVE_ABILITY_MANAGER
            .lock()
            .expect("active ability manager lock");
        let mask = manager.take_toggled_for_player(player_id);
        if mask != 0 {
            manager.sync_active_count();
        }
        mask
    };
    if toggled_mask == 0 {
        return;
    }
    for ability_id in AbilityId::ALL {
        if (toggled_mask & ability_id.bit()) != 0 {
            match ability_id {
                AbilityId::SuperBreaker => super_breaker::remove_speed_modifier(player),
                AbilityId::Berserk => berserk::remove_speed_modifier(player),
                AbilityId::GigaDrillBreaker => giga_drill_breaker::remove_speed_modifier(player),
                AbilityId::TreeFeller | AbilityId::GreenTerra => {}
            }
        }
    }
}

pub(crate) fn clear() {
    AbilityLifecycleService::clear();
    let mut manager = ACTIVE_ABILITY_MANAGER
        .lock()
        .expect("active ability manager lock");
    manager.clear_all();
    manager.sync_active_count();
}

fn apply_ability(player: &Player, ability_id: AbilityId) -> bool {
    match ability_id {
        AbilityId::SuperBreaker => activate_super_breaker(player),
        AbilityId::Berserk => activate_berserk(player),
        AbilityId::TreeFeller => activate_tree_feller(player),
        AbilityId::GreenTerra => activate_green_terra(player),
        AbilityId::GigaDrillBreaker => activate_giga_drill_breaker(player),
    }
}

fn deactivate_ability(player: &Player, ability_id: AbilityId) {
    match ability_id {
        AbilityId::SuperBreaker => deactivate_super_breaker(player),
        AbilityId::Berserk => deactivate_berserk(player),
        AbilityId::TreeFeller => deactivate_tree_feller(player),
        AbilityId::GreenTerra => deactivate_green_terra(player),
        AbilityId::GigaDrillBreaker => deactivate_giga_drill_breaker(player),
    }
}

fn show_locked(player: &Player, definition: &AbilityDefinition) {
    let messages = i18n::for_player(player);
    player.show_actionbar(TextComponent::text(&format_locked_message(
        &messages, definition,
    )));
}

fn format_locked_message(messages: &i18n::Messages, definition: &AbilityDefinition) -> String {
    messages.format(
        "ability.locked",
        &[
            ("skill", &messages.text(definition.parent_skill.name_key())),
            ("level", &definition.unlock_level),
        ],
    )
}

fn show_cooldown(player: &Player, ability_id: AbilityId, remaining: Duration) {
    let seconds = remaining
        .as_nanos()
        .div_ceil(Duration::from_secs(1).as_nanos());
    let messages = i18n::for_player(player);
    player.show_actionbar(TextComponent::text(&messages.format(
        "ability.cooldown",
        &[
            ("seconds", &seconds),
            ("ability", &messages.text(ability_id.name_key())),
        ],
    )));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_expiration_only_for_duration_abilities() {
        let ability_id = AbilityId::SuperBreaker;
        let duration = Duration::from_secs(4);
        let started = Instant::now();

        let expiration = ExpirationEntry::for_activation(1, ability_id, duration)
            .unwrap()
            .unwrap();
        assert!(
            ExpirationEntry::for_activation(2, ability_id, Duration::ZERO)
                .unwrap()
                .is_none()
        );

        assert!(expiration.expires_at >= started + duration);
        assert!(expiration.expires_at <= Instant::now() + duration);
        assert_eq!(expiration.uuid, 1);
        assert_eq!(expiration.ability_id, ability_id);
    }

    #[test]
    fn drains_due_expirations_in_order() {
        let now = Instant::now();
        let ability_id = AbilityId::SuperBreaker;
        let later = now + Duration::from_secs(1);
        let mut manager = ActiveAbilityManager::default();
        manager.push_timed(ExpirationEntry {
            expires_at: later,
            uuid: 1,
            ability_id,
        });
        manager.push_timed(ExpirationEntry {
            expires_at: now,
            uuid: 2,
            ability_id,
        });
        manager.push_timed(ExpirationEntry {
            expires_at: now - Duration::from_secs(1),
            uuid: 3,
            ability_id,
        });

        let expired = manager.take_expired(now);
        assert_eq!(
            expired.iter().map(|entry| entry.uuid).collect::<Vec<_>>(),
            [3, 2]
        );
        assert_eq!(manager.next_expiration(), Some(later));
        assert_eq!(manager.take_expired(later)[0].uuid, 1);
        assert_eq!(manager.next_expiration(), None);
    }

    #[test]
    fn toggles_abilities_and_frees_cache_when_empty_or_leaving() {
        let now = Instant::now();
        let mut manager = ActiveAbilityManager::default();

        manager.insert_toggled(1, AbilityId::SuperBreaker);
        manager.insert_toggled(1, AbilityId::SuperBreaker);
        manager.insert_toggled(1, AbilityId::Berserk);
        assert!(manager.is_active_at(1, AbilityId::SuperBreaker, now));
        assert!(manager.is_active_at(1, AbilityId::Berserk, now));
        assert!(!manager.is_active_at(1, AbilityId::TreeFeller, now));

        assert!(manager.remove_toggled(1, AbilityId::SuperBreaker));
        assert!(!manager.remove_toggled(1, AbilityId::SuperBreaker));
        assert!(!manager.is_active_at(1, AbilityId::SuperBreaker, now));
        assert!(manager.toggled_abilities.contains_key(&1));

        assert!(manager.remove_toggled(1, AbilityId::Berserk));
        assert!(!manager.toggled_abilities.contains_key(&1));

        manager.insert_toggled(2, AbilityId::TreeFeller);
        manager.insert_toggled(2, AbilityId::Berserk);
        let removed = manager.take_toggled_for_player(2);
        assert_eq!(
            removed,
            AbilityId::TreeFeller.bit() | AbilityId::Berserk.bit()
        );
        assert!(!manager.toggled_abilities.contains_key(&2));
        assert_eq!(manager.take_toggled_for_player(2), 0);
    }

    #[test]
    fn skips_deactivation_when_an_ability_is_still_active_or_toggled() {
        let now = Instant::now();
        let later = now + Duration::from_secs(5);
        let mut manager = ActiveAbilityManager::default();
        manager.push_timed(ExpirationEntry {
            expires_at: now,
            uuid: 1,
            ability_id: AbilityId::SuperBreaker,
        });
        manager.push_timed(ExpirationEntry {
            expires_at: later,
            uuid: 1,
            ability_id: AbilityId::SuperBreaker,
        });
        manager.push_timed(ExpirationEntry {
            expires_at: now,
            uuid: 2,
            ability_id: AbilityId::Berserk,
        });
        manager.insert_toggled(2, AbilityId::Berserk);

        assert!(manager.take_expired(now).is_empty());
        assert!(manager.is_active_at(1, AbilityId::SuperBreaker, now));
        assert!(manager.is_active_at(2, AbilityId::Berserk, now));
    }

    #[test]
    fn removes_timed_entries_when_transitioning_to_toggle_mode() {
        let now = Instant::now();
        let later = now + Duration::from_secs(5);
        let mut manager = ActiveAbilityManager::default();
        manager.push_timed(ExpirationEntry {
            expires_at: later,
            uuid: 1,
            ability_id: AbilityId::Berserk,
        });
        manager.push_timed(ExpirationEntry {
            expires_at: later,
            uuid: 2,
            ability_id: AbilityId::Berserk,
        });

        assert!(manager.remove_timed(1, AbilityId::Berserk, now));
        assert!(!manager.remove_timed(1, AbilityId::Berserk, now));
        assert!(!manager.is_active_at(1, AbilityId::Berserk, now));
        assert!(manager.is_active_at(2, AbilityId::Berserk, now));
    }

    #[test]
    fn formats_locked_ability_messages_in_english_and_chinese() {
        let registry: AbilityRegistry =
            toml::from_str(include_str!("../../config/abilities.toml")).unwrap();
        let giga_drill = registry.get(AbilityId::GigaDrillBreaker).unwrap();

        assert_eq!(
            format_locked_message(&i18n::Messages::bundled("en_us"), giga_drill),
            "Active ability unlocks at Excavation Lv.10"
        );
        assert_eq!(
            format_locked_message(&i18n::Messages::bundled("zh_cn"), giga_drill),
            "主动技能需要挖掘 Lv.10 解锁"
        );
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_active_abilities() {
        use std::hint::black_box;

        let mut manager = ActiveAbilityManager::default();
        let now = Instant::now();
        let abilities = AbilityId::ALL;
        for p in 1u128..=300 {
            let a = abilities[(p as usize) % abilities.len()];
            manager.push_timed(ExpirationEntry {
                expires_at: now + Duration::from_secs(10 + (p as u64 % 5)),
                uuid: p,
                ability_id: a,
            });
            if p % 3 == 0 {
                let toggled = abilities[((p as usize) + 1) % abilities.len()];
                manager.insert_toggled(p, toggled);
            }
        }

        let t_check = Instant::now();
        let mut active = 0usize;
        for i in 0u128..100_000 {
            let p = (i % 350) + 1;
            let a = abilities[(i as usize) % abilities.len()];
            if manager.is_active_at(p, a, now) {
                active += 1;
            }
        }
        black_box(active);
        let check_elapsed = t_check.elapsed();

        let t_exp = Instant::now();
        let expired = manager.take_expired(now + Duration::from_secs(20));
        black_box(expired.len());
        let exp_elapsed = t_exp.elapsed();

        println!(
            "[BENCH] active_abilities_300ccu: 100k_is_active={:?}, 300_take_expired={:?}",
            check_elapsed, exp_elapsed
        );
    }
}
