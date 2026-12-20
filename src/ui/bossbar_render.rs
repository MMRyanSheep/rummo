use std::fmt::{self, Display};
use std::future::Future;
use std::pin::Pin;
use std::time::Instant;

use pumpkin_plugin_api::Server;

use super::bossbar_manager::{BossBarManager, run_concurrent_unit_batch};
use crate::i18n::{self, Messages};
use crate::skills::skill_manager::{SkillInfo, SkillType, to_pumpkin_uuid};

const RENDER_CONCURRENCY: usize = 32;

pub(super) async fn render_dirty(manager: &BossBarManager, server: &Server, now: Instant) {
    let due = manager.take_due_dirty(now);
    if due.is_empty() {
        return;
    }
    for chunk in due.chunks(RENDER_CONCURRENCY) {
        let mut futures: Vec<Pin<Box<dyn Future<Output = ()> + '_>>> =
            Vec::with_capacity(chunk.len());
        for &(skill, info) in chunk {
            futures.push(Box::pin(async move {
                let Some(player) = server.get_player_by_uuid(to_pumpkin_uuid(info.player_uuid))
                else {
                    manager.clear_dirty_if_unchanged(skill, info);
                    return;
                };
                let (title, progress) = presentation(&i18n::for_player(&player), skill, info);
                let Some(bar) = manager.get_or_create_bar(info.player_uuid, &title) else {
                    manager.clear_dirty_if_unchanged(skill, info);
                    return;
                };
                bar.sync_presentation(&title, progress).await;
                if !bar.is_visible() && manager.is_current_bar(info.player_uuid, &bar) {
                    bar.show(player).await;
                    if !manager.is_current_bar(info.player_uuid, &bar) {
                        bar.remove_all().await;
                    }
                }
                manager.clear_rendered(&bar, skill, info);
            }));
        }
        run_concurrent_unit_batch(futures).await;
    }
}

fn presentation(messages: &Messages, skill: SkillType, info: SkillInfo) -> (String, f32) {
    let name = messages.text(skill.name_key());
    let level = info.level;
    match info.required_experience {
        Some(required) => {
            let exp = FormattedXp(info.experience);
            let req = FormattedXp(required);
            (
                messages.format(
                    "bossbar.progress",
                    &[
                        ("skill", &name),
                        ("level", &level),
                        ("experience", &exp),
                        ("required", &req),
                    ],
                ),
                (f64::from(info.experience) / f64::from(required)).clamp(0.0, 1.0) as f32,
            )
        }
        None => (
            messages.format("bossbar.max", &[("skill", &name), ("level", &level)]),
            1.0,
        ),
    }
}

struct FormattedXp(u32);

impl Display for FormattedXp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut value = self.0;
        if value < 1_000 {
            return write!(f, "{value}");
        }
        // Max u32 is 4,294,967,295 (13 ASCII bytes).
        let mut buf = [0u8; 16];
        let mut pos = buf.len();
        let mut digits = 0u8;
        while value > 0 {
            if digits == 3 {
                pos -= 1;
                buf[pos] = b',';
                digits = 0;
            }
            pos -= 1;
            buf[pos] = b'0' + (value % 10) as u8;
            value /= 10;
            digits += 1;
        }
        if let Ok(text) = std::str::from_utf8(&buf[pos..]) {
            f.write_str(text)
        } else {
            Ok(())
        }
    }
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

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_bossbar_render_format() {
        use std::hint::black_box;

        let messages = Messages::bundled("zh_cn");
        let start = Instant::now();
        let mut bytes = 0usize;
        for i in 0u32..7_500 {
            let info = SkillInfo {
                player_uuid: u128::from((i % 300) + 1),
                skill_id: SkillType::Mining.id(),
                level: (i % 99) + 1,
                experience: (i * 17) % 2400,
                required_experience: Some(2400),
            };
            let (title, health) = presentation(&messages, SkillType::Mining, info);
            bytes += title.len() + (health as usize);
        }
        black_box(bytes);
        println!("[BENCH] bossbar_render_7500_fmt: {:?}", start.elapsed());
    }
}
