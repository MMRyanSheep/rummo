use std::time::Instant;

use pumpkin_plugin_api::Server;

use super::bossbar_manager::BossBarManager;
use crate::i18n::{self, Messages};
use crate::skills::skill_manager::{SkillInfo, SkillType, to_pumpkin_uuid};

pub(super) async fn render_dirty(manager: &BossBarManager, server: &Server, now: Instant) {
    for (skill, info) in manager.take_due_dirty(now) {
        let Some(player) = server.get_player_by_uuid(to_pumpkin_uuid(info.player_uuid)) else {
            continue;
        };
        let (title, progress) = presentation(&i18n::for_player(&player), skill, info);
        let Some(bar) = manager.get_or_create_bar(info.player_uuid, &title) else {
            continue;
        };
        bar.sync_presentation(&title, progress).await;
        if !bar.is_visible() && manager.is_current_bar(info.player_uuid, &bar) {
            bar.show(player).await;
        }
        manager.clear_rendered(&bar, skill, info);
    }
}

fn presentation(messages: &Messages, skill: SkillType, info: SkillInfo) -> (String, f32) {
    let name = messages.text(skill.name_key());
    let level = info.level;
    match info.required_experience {
        Some(required) => (
            messages.format(
                "bossbar.progress",
                &[
                    ("skill", &name),
                    ("level", &level),
                    ("experience", &format_xp(info.experience)),
                    ("required", &format_xp(required)),
                ],
            ),
            (f64::from(info.experience) / f64::from(required)).clamp(0.0, 1.0) as f32,
        ),
        None => (
            messages.format("bossbar.max", &[("skill", &name), ("level", &level)]),
            1.0,
        ),
    }
}

fn format_xp(experience: u32) -> String {
    let digits = experience.to_string();
    let mut formatted = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            formatted.push(',');
        }
        formatted.push(digit);
    }
    formatted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_boss_bar_shows_whole_experience() {
        let skill = SkillType::Axes;
        let info = SkillInfo {
            player_uuid: 1,
            skill_id: skill.id(),
            level: 2,
            experience: 55,
            required_experience: Some(110),
        };

        assert_eq!(
            presentation(&Messages::bundled("zh_cn"), skill, info),
            ("斧技 Lv.2 — 55 / 110 XP".into(), 0.5),
        );
        assert_eq!(
            presentation(&Messages::bundled("en_us"), skill, info),
            ("Axes Lv.2 — 55 / 110 XP".into(), 0.5),
        );
    }
}
