use std::fmt::Display;
use std::path::Path;

use pumpkin_plugin_api::common::{NamedColor, RgbColor};
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::{Player, Result, Server};
use serde::Deserialize;

use super::skill_manager::SkillType;
use crate::config;
use crate::i18n::{self, Messages};

const DEFAULT_CONFIG: &str = include_str!("../../config/announcements.toml");
const MESSAGE_KEY: &str = "announcement.level_milestone";
const ALLOWED_PLACEHOLDERS: &[&str] = &["player", "skill", "level"];
const LEGACY_COLOR_PREFIX: char = '&';

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawAnnouncementConfig {
    enabled: bool,
    levels: Vec<u32>,
    color: String,
    message: String,
}

impl Default for RawAnnouncementConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            levels: vec![10, 25, 50, 75, 100],
            color: "gold".to_owned(),
            message: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AnnouncementColor {
    Named(NamedColor),
    Rgb(u8, u8, u8),
}

impl AnnouncementColor {
    fn parse(value: &str) -> std::result::Result<Self, String> {
        if let Some(hex) = value.strip_prefix('#') {
            return parse_hex_color(hex)
                .ok_or_else(|| format!("invalid announcement color {value:?}"));
        }
        let named = match value.to_ascii_lowercase().as_str() {
            "black" => NamedColor::Black,
            "dark_blue" => NamedColor::DarkBlue,
            "dark_green" => NamedColor::DarkGreen,
            "dark_aqua" => NamedColor::DarkAqua,
            "dark_red" => NamedColor::DarkRed,
            "dark_purple" => NamedColor::DarkPurple,
            "gold" => NamedColor::Gold,
            "gray" => NamedColor::Gray,
            "dark_gray" => NamedColor::DarkGray,
            "blue" => NamedColor::Blue,
            "green" => NamedColor::Green,
            "aqua" => NamedColor::Aqua,
            "red" => NamedColor::Red,
            "light_purple" => NamedColor::LightPurple,
            "yellow" => NamedColor::Yellow,
            "white" => NamedColor::White,
            _ => return Err(format!("invalid announcement color {value:?}")),
        };
        Ok(Self::Named(named))
    }

    fn apply(self, component: TextComponent) -> TextComponent {
        match self {
            Self::Named(color) => component.color_named(color),
            Self::Rgb(r, g, b) => component.color_rgb(RgbColor { r, g, b }),
        }
    }
}

pub(super) struct LevelAnnouncements {
    enabled: bool,
    levels: Vec<u32>,
    color: AnnouncementColor,
    message: Option<String>,
}

impl LevelAnnouncements {
    pub(super) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, Self::from_raw)
    }

    fn from_raw(mut raw: RawAnnouncementConfig) -> Result<Self> {
        if raw.levels.contains(&0) {
            return Err("levels must be at least 1".into());
        }
        raw.levels.sort_unstable();
        raw.levels.dedup();

        let color = AnnouncementColor::parse(&raw.color)?;
        let message = if raw.message.is_empty() {
            None
        } else {
            if raw.message.trim().is_empty() {
                return Err("message must not be blank".into());
            }
            if let Some(unknown) = i18n::unknown_placeholder(&raw.message, ALLOWED_PLACEHOLDERS) {
                return Err(format!("message uses unknown placeholder {{{unknown}}}"));
            }
            Some(raw.message)
        };

        Ok(Self {
            enabled: raw.enabled,
            levels: raw.levels,
            color,
            message,
        })
    }

    /// Returns the highest configured milestone crossed between `previous_level` and `new_level`.
    pub(super) fn milestone_reached(&self, previous_level: u32, new_level: u32) -> Option<u32> {
        if !self.enabled || new_level <= previous_level {
            return None;
        }
        self.levels
            .iter()
            .copied()
            .rfind(|&level| level > previous_level && level <= new_level)
    }

    pub(super) fn announce_if_milestone(
        &self,
        server: &Server,
        player: &Player,
        skill: SkillType,
        previous_level: u32,
        new_level: u32,
    ) {
        let Some(milestone) = self.milestone_reached(previous_level, new_level) else {
            return;
        };
        let player_name = player.get_name();
        let players = server.get_all_players();
        if players.is_empty() {
            return;
        }
        // Custom templates without `{skill}` produce identical text for every locale.
        if let Some(template) = self.message.as_deref()
            && !template.contains("{skill}")
        {
            let args: [(&str, &dyn Display); 2] = [("player", &player_name), ("level", &milestone)];
            let text = i18n::format_template(template, &args);
            let legacy = has_legacy_formatting(&text);
            for recipient in players {
                recipient.send_system_message(self.build_component_known(&text, legacy), false);
            }
            return;
        }
        // Cache rendered text per distinct loaded Messages table (typically 1-2 locales across 300 players).
        let mut rendered_by_locale: Vec<(usize, String, bool)> = Vec::with_capacity(4);
        for recipient in players {
            let messages = i18n::for_player(&recipient);
            let ptr = std::sync::Arc::as_ptr(&messages) as usize;
            let index =
                if let Some(index) = rendered_by_locale.iter().position(|(p, _, _)| *p == ptr) {
                    index
                } else {
                    let text = self.render(&messages, &player_name, skill, milestone);
                    let legacy = has_legacy_formatting(&text);
                    rendered_by_locale.push((ptr, text, legacy));
                    rendered_by_locale.len() - 1
                };
            let (_, ref text, legacy) = rendered_by_locale[index];
            recipient.send_system_message(self.build_component_known(text, legacy), false);
        }
    }

    fn render(
        &self,
        messages: &Messages,
        player_name: &str,
        skill: SkillType,
        level: u32,
    ) -> String {
        let skill_name = messages.text(skill.name_key());
        let args: [(&str, &dyn Display); 3] = [
            ("player", &player_name),
            ("skill", &skill_name),
            ("level", &level),
        ];
        match self.message.as_deref() {
            Some(template) => i18n::format_template(template, &args),
            None => messages.format(MESSAGE_KEY, &args),
        }
    }

    fn build_component_known(&self, text: &str, legacy: bool) -> TextComponent {
        if legacy {
            self.color.apply(TextComponent::text("")).add_child(
                TextComponent::from_legacy_string_with_code(text, LEGACY_COLOR_PREFIX),
            )
        } else {
            self.color.apply(TextComponent::text(text))
        }
    }
}

fn parse_hex_color(hex: &str) -> Option<AnnouncementColor> {
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(AnnouncementColor::Rgb(r, g, b))
}

fn has_legacy_formatting(text: &str) -> bool {
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == LEGACY_COLOR_PREFIX
            && let Some(&code) = chars.peek()
            && matches!(
                code.to_ascii_lowercase(),
                '0'..='9' | 'a'..='f' | 'k'..='o' | 'r'
            )
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn parse_config(contents: &str) -> Result<LevelAnnouncements> {
        let raw: RawAnnouncementConfig = toml::from_str(contents).map_err(|e| e.to_string())?;
        LevelAnnouncements::from_raw(raw)
    }

    #[test]
    fn loads_default_announcement_config() {
        let announcements = parse_config(DEFAULT_CONFIG).unwrap();
        assert!(announcements.enabled);
        assert_eq!(announcements.levels, vec![10, 25, 50, 75, 100]);
        assert_eq!(
            announcements.color,
            AnnouncementColor::Named(NamedColor::Gold)
        );
        assert_eq!(announcements.message, None);
    }

    #[test]
    fn normalizes_levels_and_parses_named_and_hex_colors() {
        let announcements = parse_config(
            "enabled = true\nlevels = [50, 10, 50, 25]\ncolor = \"#ffAA00\"\nmessage = \"[Server] {player} -> {level}\"\n",
        )
        .unwrap();
        assert_eq!(announcements.levels, vec![10, 25, 50]);
        assert_eq!(
            announcements.color,
            AnnouncementColor::Rgb(0xff, 0xaa, 0x00)
        );
        assert_eq!(
            announcements.message.as_deref(),
            Some("[Server] {player} -> {level}")
        );

        let empty_levels = parse_config("levels = []\ncolor = \"Aqua\"\n").unwrap();
        assert!(empty_levels.levels.is_empty());
        assert_eq!(
            empty_levels.color,
            AnnouncementColor::Named(NamedColor::Aqua)
        );
    }

    #[test]
    fn rejects_invalid_announcement_configs() {
        for contents in [
            "levels = [0, 10]\n",
            "color = \"cyan\"\n",
            "color = \"#fff\"\n",
            "color = \"#gggggg\"\n",
            "message = \"   \"\n",
            "message = \"{player} reached {lvl}\"\n",
            "unknown_key = true\n",
        ] {
            assert!(parse_config(contents).is_err(), "{contents}");
        }
    }

    #[test]
    fn restores_defaults_when_announcement_config_file_is_invalid() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-announcements-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        let invalid = "levels = [0]\n";
        fs::write(&path, invalid).unwrap();
        let announcements = LevelAnnouncements::load(&path).unwrap();
        assert!(announcements.enabled);
        assert_eq!(announcements.levels, vec![10, 25, 50, 75, 100]);
        assert_eq!(
            announcements.color,
            AnnouncementColor::Named(NamedColor::Gold)
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);
        let backup = path.with_added_extension("bak");
        assert_eq!(fs::read_to_string(&backup).unwrap(), invalid);

        fs::remove_file(backup).unwrap();
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn selects_highest_crossed_milestone_on_upward_level_change() {
        let announcements = parse_config(DEFAULT_CONFIG).unwrap();

        assert_eq!(announcements.milestone_reached(1, 9), None);
        assert_eq!(announcements.milestone_reached(9, 10), Some(10));
        assert_eq!(announcements.milestone_reached(9, 12), Some(10));
        assert_eq!(announcements.milestone_reached(10, 10), None);
        assert_eq!(announcements.milestone_reached(10, 11), None);
        assert_eq!(announcements.milestone_reached(1, 55), Some(50));
        assert_eq!(announcements.milestone_reached(1, 100), Some(100));
        assert_eq!(announcements.milestone_reached(100, 100), None);
        assert_eq!(announcements.milestone_reached(60, 50), None);
        assert_eq!(announcements.milestone_reached(50, 10), None);

        let disabled = parse_config("enabled = false\n").unwrap();
        assert_eq!(disabled.milestone_reached(9, 10), None);
    }

    #[test]
    fn renders_localized_default_and_custom_templates() {
        let english = Messages::bundled("en_us");
        let chinese = Messages::bundled("zh_cn");

        let default_announcements = parse_config(DEFAULT_CONFIG).unwrap();
        assert_eq!(
            default_announcements.render(&english, "Steve", SkillType::Mining, 25),
            "Steve reached Mining Lv.25!"
        );
        assert_eq!(
            default_announcements.render(&chinese, "Steve", SkillType::Mining, 25),
            "恭喜 Steve 的挖矿技能达到 Lv.25！"
        );

        let custom =
            parse_config("message = \"&6[Rummo] &e{player} &fhit &b{skill} Lv.{level}!\"\n")
                .unwrap();
        assert_eq!(
            custom.render(&english, "{level}", SkillType::Swords, 50),
            "&6[Rummo] &e{level} &fhit &bSwords Lv.50!"
        );
        assert_eq!(
            custom.render(&chinese, "Alex", SkillType::Swords, 50),
            "&6[Rummo] &eAlex &fhit &b剑术 Lv.50!"
        );
    }

    #[test]
    fn detects_legacy_formatting_codes() {
        assert!(has_legacy_formatting("&6Gold text"));
        assert!(has_legacy_formatting("&&6Gold text"));
        assert!(has_legacy_formatting("Prefix &LBold"));
        assert!(has_legacy_formatting("Reset &r"));
        assert!(!has_legacy_formatting("Plain text"));
        assert!(!has_legacy_formatting("A & B"));
        assert!(!has_legacy_formatting("Trailing &"));
        assert!(!has_legacy_formatting("&z invalid"));
    }
}
