use std::cmp::{Ordering, Reverse};
use std::collections::binary_heap::PeekMut;
use std::collections::{BinaryHeap, HashMap};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use pumpkin_plugin_api::Player;
use pumpkin_plugin_api::text::TextComponent;

use super::ability_lifecycle_service::AbilityLifecycleService;
use super::ability_manager::AbilityId;
use super::ability_registry::AbilityRegistry;
use super::cooldown_manager::CooldownManager;
use super::mining::super_breaker::{self, activate_super_breaker, deactivate_super_breaker};
use super::unarmed::berserk::{self, activate_berserk, deactivate_berserk};
use super::woodcutting::tree_feller::{activate_tree_feller, deactivate_tree_feller};
use crate::i18n;
use crate::skills::skill_manager::{SkillManager, player_uuid};

type Uuid = u128;

pub(super) static ACTIVE_ABILITY_MANAGER: LazyLock<Mutex<ActiveAbilityManager>> =
    LazyLock::new(|| Mutex::new(ActiveAbilityManager::default()));

#[derive(Default)]
pub(crate) struct ActiveAbilityManager {
    expiration_queue: BinaryHeap<Reverse<ExpirationEntry>>,
    toggled_abilities: HashMap<Uuid, Vec<AbilityId>>,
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
    pub(super) fn next_expiration(&self) -> Option<Instant> {
        self.expiration_queue.peek().map(|entry| entry.0.expires_at)
    }

    pub(super) fn take_expired(&mut self, now: Instant) -> Vec<ExpirationEntry> {
        let mut expired = Vec::new();
        while let Some(entry) = self
            .expiration_queue
            .peek_mut()
            .filter(|entry| entry.0.expires_at <= now)
        {
            expired.push(PeekMut::pop(entry).0);
        }
        expired.retain(|entry| !self.is_active_at(entry.uuid, entry.ability_id, now));
        expired
    }

    fn is_toggled(&self, player_id: Uuid, ability_id: AbilityId) -> bool {
        self.toggled_abilities
            .get(&player_id)
            .is_some_and(|abilities| abilities.contains(&ability_id))
    }

    fn insert_toggled(&mut self, player_id: Uuid, ability_id: AbilityId) {
        let abilities = self.toggled_abilities.entry(player_id).or_default();
        if !abilities.contains(&ability_id) {
            abilities.push(ability_id);
        }
    }

    fn remove_toggled(&mut self, player_id: Uuid, ability_id: AbilityId) -> bool {
        let Some(abilities) = self.toggled_abilities.get_mut(&player_id) else {
            return false;
        };
        let Some(index) = abilities.iter().position(|id| *id == ability_id) else {
            return false;
        };
        abilities.swap_remove(index);
        if abilities.is_empty() {
            self.toggled_abilities.remove(&player_id);
        }
        true
    }

    fn take_toggled_for_player(&mut self, player_id: Uuid) -> Vec<AbilityId> {
        self.toggled_abilities
            .remove(&player_id)
            .unwrap_or_default()
    }

    fn remove_timed(&mut self, player_id: Uuid, ability_id: AbilityId, now: Instant) -> bool {
        let mut was_active = false;
        self.expiration_queue.retain(|Reverse(entry)| {
            if entry.uuid == player_id && entry.ability_id == ability_id {
                if entry.expires_at > now {
                    was_active = true;
                }
                false
            } else {
                true
            }
        });
        was_active
    }

    fn is_active_at(&self, player_id: Uuid, ability_id: AbilityId, now: Instant) -> bool {
        self.is_toggled(player_id, ability_id)
            || self.expiration_queue.iter().any(|Reverse(entry)| {
                entry.uuid == player_id && entry.ability_id == ability_id && entry.expires_at > now
            })
    }

    fn clear_all(&mut self) {
        self.expiration_queue.clear();
        self.toggled_abilities.clear();
    }
}

pub(crate) fn activate(registry: &AbilityRegistry, ability_id: AbilityId, player: &Player) {
    let Some(definition) = registry.get(ability_id) else {
        return;
    };
    let player_id = player_uuid(player);

    // Always allow turning off an active toggled ability, even if the player's level was lowered.
    let was_toggled = ACTIVE_ABILITY_MANAGER
        .lock()
        .expect("active ability manager lock")
        .remove_toggled(player_id, ability_id);
    if was_toggled {
        deactivate_ability(player, ability_id);
        return;
    }

    let skill_level = match SkillManager::get_skill(player, definition.parent_skill) {
        Ok(skill) => Some(skill.level),
        Err(error) => {
            tracing::error!(
                %error,
                ?ability_id,
                "Failed to read skill level for ability activation"
            );
            None
        }
    };

    if skill_level.is_some_and(|level| definition.is_toggle_mode(level)) {
        let now = Instant::now();
        let was_timed = ACTIVE_ABILITY_MANAGER
            .lock()
            .expect("active ability manager lock")
            .remove_timed(player_id, ability_id, now);
        if was_timed {
            deactivate_ability(player, ability_id);
            return;
        }
        if apply_ability(player, ability_id) {
            ACTIVE_ABILITY_MANAGER
                .lock()
                .expect("active ability manager lock")
                .insert_toggled(player_id, ability_id);
        }
        return;
    }

    let duration = skill_level.map_or(definition.base_duration, |level| {
        definition.duration_at_level(level)
    });
    let cooldown = skill_level.map_or(definition.base_cooldown, |level| {
        definition.cooldown_at_level(level)
    });
    let expiration = match ExpirationEntry::for_activation(player_id, ability_id, duration) {
        Ok(expiration) => expiration,
        Err(error) => {
            tracing::error!(?ability_id, %error, "Failed to activate ability");
            return;
        }
    };

    if matches!(ability_id, AbilityId::SuperBreaker | AbilityId::Berserk)
        && player.as_entity().as_living().is_none()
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
        ACTIVE_ABILITY_MANAGER
            .lock()
            .expect("active ability manager lock")
            .expiration_queue
            .push(Reverse(expiration));
        AbilityLifecycleService::schedule_next();
    }
}

/// Whether the player's ability is currently toggled on or has not expired yet.
pub(crate) fn is_active(player_id: u128, ability_id: AbilityId) -> bool {
    let now = Instant::now();
    ACTIVE_ABILITY_MANAGER
        .lock()
        .expect("active ability manager lock")
        .is_active_at(player_id, ability_id, now)
}

/// Turns off any toggled abilities held by a disconnecting player and frees their cache entry.
pub(crate) fn on_player_leave(player: &Player) {
    let player_id = player_uuid(player);
    let toggled = ACTIVE_ABILITY_MANAGER
        .lock()
        .expect("active ability manager lock")
        .take_toggled_for_player(player_id);
    for ability_id in toggled {
        match ability_id {
            AbilityId::SuperBreaker => super_breaker::remove_speed_modifier(player),
            AbilityId::Berserk => berserk::remove_speed_modifier(player),
            AbilityId::TreeFeller => {}
        }
    }
}

pub(crate) fn clear() {
    ACTIVE_ABILITY_MANAGER
        .lock()
        .expect("active ability manager lock")
        .clear_all();
}

fn apply_ability(player: &Player, ability_id: AbilityId) -> bool {
    match ability_id {
        AbilityId::SuperBreaker => activate_super_breaker(player),
        AbilityId::Berserk => activate_berserk(player),
        AbilityId::TreeFeller => activate_tree_feller(player),
    }
}

fn deactivate_ability(player: &Player, ability_id: AbilityId) {
    match ability_id {
        AbilityId::SuperBreaker => deactivate_super_breaker(player),
        AbilityId::Berserk => deactivate_berserk(player),
        AbilityId::TreeFeller => deactivate_tree_feller(player),
    }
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
    player.show_title(TextComponent::text(""));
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
        let expiration_queue = BinaryHeap::from([
            Reverse(ExpirationEntry {
                expires_at: later,
                uuid: 1,
                ability_id,
            }),
            Reverse(ExpirationEntry {
                expires_at: now,
                uuid: 2,
                ability_id,
            }),
            Reverse(ExpirationEntry {
                expires_at: now - Duration::from_secs(1),
                uuid: 3,
                ability_id,
            }),
        ]);

        let mut manager = ActiveAbilityManager {
            expiration_queue,
            toggled_abilities: HashMap::new(),
        };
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
        assert_eq!(removed, vec![AbilityId::TreeFeller, AbilityId::Berserk]);
        assert!(!manager.toggled_abilities.contains_key(&2));
        assert!(manager.take_toggled_for_player(2).is_empty());
    }

    #[test]
    fn skips_deactivation_when_an_ability_is_still_active_or_toggled() {
        let now = Instant::now();
        let later = now + Duration::from_secs(5);
        let mut manager = ActiveAbilityManager {
            expiration_queue: BinaryHeap::from([
                Reverse(ExpirationEntry {
                    expires_at: now,
                    uuid: 1,
                    ability_id: AbilityId::SuperBreaker,
                }),
                Reverse(ExpirationEntry {
                    expires_at: later,
                    uuid: 1,
                    ability_id: AbilityId::SuperBreaker,
                }),
                Reverse(ExpirationEntry {
                    expires_at: now,
                    uuid: 2,
                    ability_id: AbilityId::Berserk,
                }),
            ]),
            toggled_abilities: HashMap::new(),
        };
        manager.insert_toggled(2, AbilityId::Berserk);

        assert!(manager.take_expired(now).is_empty());
        assert!(manager.is_active_at(1, AbilityId::SuperBreaker, now));
        assert!(manager.is_active_at(2, AbilityId::Berserk, now));
    }

    #[test]
    fn removes_timed_entries_when_transitioning_to_toggle_mode() {
        let now = Instant::now();
        let later = now + Duration::from_secs(5);
        let mut manager = ActiveAbilityManager {
            expiration_queue: BinaryHeap::from([
                Reverse(ExpirationEntry {
                    expires_at: later,
                    uuid: 1,
                    ability_id: AbilityId::Berserk,
                }),
                Reverse(ExpirationEntry {
                    expires_at: later,
                    uuid: 2,
                    ability_id: AbilityId::Berserk,
                }),
            ]),
            toggled_abilities: HashMap::new(),
        };

        assert!(manager.remove_timed(1, AbilityId::Berserk, now));
        assert!(!manager.remove_timed(1, AbilityId::Berserk, now));
        assert!(!manager.is_active_at(1, AbilityId::Berserk, now));
        assert!(manager.is_active_at(2, AbilityId::Berserk, now));
    }
}
