use pumpkin_plugin_api::{
    Attribute, AttributeModifier, ModifierOperation, Player, text::TextComponent,
};

use crate::abilities::ability_manager::AbilityId;
use crate::abilities::active_ability_manager;
use crate::i18n;

const SPEED_MODIFIER_ID: &str = "rummo:giga_drill_breaker";

pub(crate) fn activate_giga_drill_breaker(player: &Player) -> bool {
    let Some(living) = player.as_entity().as_living() else {
        return false;
    };
    living.add_attribute_modifier(
        Attribute::MiningEfficiency,
        &AttributeModifier {
            id: SPEED_MODIFIER_ID.into(),
            amount: 444.0,
            operation: ModifierOperation::Add,
        },
    );
    let messages = i18n::for_player(player);
    player.show_actionbar(TextComponent::text(
        messages.text("ability.giga_drill_breaker.activated"),
    ));
    true
}

pub(crate) fn deactivate_giga_drill_breaker(player: &Player) {
    let Some(living) = player.as_entity().as_living() else {
        return;
    };
    let messages = i18n::for_player(player);
    player.show_actionbar(TextComponent::text(
        messages.text("ability.giga_drill_breaker.expired"),
    ));
    living.remove_attribute_modifier(Attribute::MiningEfficiency, SPEED_MODIFIER_ID);
}

/// Removes a saved speed bonus left by a player who was offline when Giga Drill Breaker expired.
pub(crate) fn remove_stale_speed_modifier_for_uuid(player: &Player, uuid: u128) {
    if !active_ability_manager::is_active(uuid, AbilityId::GigaDrillBreaker) {
        remove_speed_modifier(player);
    }
}

pub(crate) fn remove_speed_modifier(player: &Player) {
    if let Some(living) = player.as_entity().as_living() {
        living.remove_attribute_modifier(Attribute::MiningEfficiency, SPEED_MODIFIER_ID);
    }
}
