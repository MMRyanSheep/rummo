use pumpkin_plugin_api::events::{EntityShootBowEvent, EventHandler, EventPriority, EventRef};
use pumpkin_plugin_api::{Context, Server};

use super::player_index;
use crate::skills::archery;
use crate::skills::archery::shot_tracker as archery_shot_tracker;
use crate::skills::crossbows;
use crate::skills::crossbows::shot_tracker as crossbows_shot_tracker;
use crate::skills::skill_manager::from_pumpkin_uuid;

// FIXME(pumpkin-upstream): Upstream Pumpkin's player `BowItem` and `CrossbowItem` do not fire
// `EntityShootBowEvent` yet, so player shots are not recorded in-game until upstream wires it.
pub(crate) fn register(context: &Context) {
    context.register_event_handler(EntityShootBow, EventPriority::Highest, true);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ShootWeapon {
    Bow,
    Crossbow,
}

fn classify_weapon(weapon_name: &str) -> Option<ShootWeapon> {
    if archery::is_bow(weapon_name) {
        Some(ShootWeapon::Bow)
    } else if crossbows::is_crossbow(weapon_name) {
        Some(ShootWeapon::Crossbow)
    } else {
        None
    }
}

struct EntityShootBow;

impl EventHandler<EntityShootBowEvent> for EntityShootBow {
    async fn handle(&self, server: Server, event: EventRef<'_, EntityShootBowEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }
        let Some((shooter, shooter_uuid)) =
            player_index::get_player_with_uuid(&server, data.entity_id)
        else {
            return;
        };
        match classify_weapon(&data.weapon_name) {
            Some(ShootWeapon::Bow) => {
                archery_shot_tracker::record_shot_uuid(shooter_uuid, data.force);
                crossbows_shot_tracker::clear_pending_uuid(shooter_uuid);
            }
            Some(ShootWeapon::Crossbow) => {
                archery_shot_tracker::clear_player_uuid(shooter_uuid);
                let world_uuid = from_pumpkin_uuid(shooter.get_world().get_uuid());
                crossbows_shot_tracker::record_pending_uuid(shooter_uuid, world_uuid);
            }
            None => {
                archery_shot_tracker::clear_player_uuid(shooter_uuid);
                crossbows_shot_tracker::clear_pending_uuid(shooter_uuid);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_vanilla_bows_crossbows_and_rejects_other_weapons() {
        assert_eq!(classify_weapon("minecraft:bow"), Some(ShootWeapon::Bow));
        assert_eq!(classify_weapon("bow"), Some(ShootWeapon::Bow));
        assert_eq!(
            classify_weapon("minecraft:crossbow"),
            Some(ShootWeapon::Crossbow)
        );
        assert_eq!(classify_weapon("crossbow"), Some(ShootWeapon::Crossbow));
        for other in ["custom:bow", "custom:crossbow", "minecraft:trident", ""] {
            assert_eq!(classify_weapon(other), None, "{other}");
        }
    }
}
