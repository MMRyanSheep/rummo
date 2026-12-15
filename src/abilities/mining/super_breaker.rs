use pumpkin_plugin_api::{
    Attribute, AttributeModifier, ModifierOperation, Player, text::TextComponent,
};

use crate::abilities::ability_manager::AbilityId;
use crate::abilities::active_ability_manager;
use crate::i18n;
use crate::skills::skill_manager::player_uuid;

const SPEED_MODIFIER_ID: &str = "rummo:super_breaker";

pub(crate) fn activate_super_breaker(player: &Player) -> bool {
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
        messages.text("ability.super_breaker.activated"),
    ));
    player.show_title(TextComponent::text(""));
    true
}

pub(crate) fn deactivate_super_breaker(player: &Player) {
    if player.as_entity().as_living().is_none() {
        return;
    }
    let messages = i18n::for_player(player);
    player.show_actionbar(TextComponent::text(
        messages.text("ability.super_breaker.expired"),
    ));
    player.show_title(TextComponent::text(""));
    remove_speed_modifier(player);
}

pub(crate) fn remove_stale_speed_modifier(player: &Player) {
    if !active_ability_manager::is_active(player_uuid(player), AbilityId::SuperBreaker) {
        remove_speed_modifier(player);
    }
}

pub(crate) fn remove_speed_modifier(player: &Player) {
    if let Some(living) = player.as_entity().as_living() {
        living.remove_attribute_modifier(Attribute::MiningEfficiency, SPEED_MODIFIER_ID);
    }
}
