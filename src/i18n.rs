use std::collections::{HashMap, HashSet};
use std::fmt::{Display, Write as _};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::{Arc, Mutex};

use pumpkin_plugin_api::command::CommandSender;
use pumpkin_plugin_api::{Player, Result};
use serde::Deserialize;
use toml::{Table, Value};

use crate::config;
use crate::fast_hash::FxHashMap;

const DEFAULT_CONFIG: &str = include_str!("../config/language.toml");
const FALLBACK_LOCALE: &str = "en_us";
const BUNDLED: &[(&str, &str)] = &[
    (FALLBACK_LOCALE, include_str!("../config/lang/en_us.toml")),
    ("zh_cn", include_str!("../config/lang/zh_cn.toml")),
];

static LANGUAGES: Mutex<Option<Languages>> = Mutex::new(None);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LanguageConfig {
    default: String,
}

struct Languages {
    by_locale: FxHashMap<String, Arc<Messages>>,
    default: Arc<Messages>,
    fallback: Arc<Messages>,
}

#[derive(Debug)]
enum TemplatePart {
    Literal(Box<str>),
    Placeholder(Box<str>),
}

#[derive(Debug)]
struct CompiledMessage {
    raw: String,
    parts: Box<[TemplatePart]>,
    hint_len: usize,
}

impl CompiledMessage {
    fn new(raw: String) -> Self {
        let parts = parse_template_parts(&raw);
        let hint_len = raw.len() + 16;
        Self {
            raw,
            parts,
            hint_len,
        }
    }
}

fn parse_template_parts(template: &str) -> Box<[TemplatePart]> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        literal.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        if let Some(end) = rest.find('}') {
            let name = &rest[..end];
            if !name.is_empty() && !name.contains('{') {
                if !literal.is_empty() {
                    parts.push(TemplatePart::Literal(
                        std::mem::take(&mut literal).into_boxed_str(),
                    ));
                }
                parts.push(TemplatePart::Placeholder(name.into()));
                rest = &rest[end + 1..];
                continue;
            }
        }
        literal.push('{');
    }
    literal.push_str(rest);
    if !literal.is_empty() {
        parts.push(TemplatePart::Literal(literal.into_boxed_str()));
    }
    parts.into_boxed_slice()
}

#[derive(Debug, Default)]
pub(crate) struct Messages(FxHashMap<String, CompiledMessage>);

impl Messages {
    fn from_raw(raw: FxHashMap<String, String>) -> Self {
        let mut compiled = FxHashMap::with_capacity_and_hasher(raw.len(), Default::default());
        for (key, value) in raw {
            compiled.insert(key, CompiledMessage::new(value));
        }
        Self(compiled)
    }

    /// Returns the message for `key`, or the key itself if it is missing.
    pub(crate) fn text<'a>(&'a self, key: &'a str) -> &'a str {
        self.0.get(key).map_or_else(
            || {
                tracing::error!(key, "Missing translation");
                key
            },
            |entry| entry.raw.as_str(),
        )
    }

    /// Replaces each `{name}` placeholder in the message with the matching argument.
    pub(crate) fn format(&self, key: &str, args: &[(&str, &dyn Display)]) -> String {
        let Some(entry) = self.0.get(key) else {
            tracing::error!(key, "Missing translation");
            return format_template(key, args);
        };
        let mut text = String::with_capacity(entry.hint_len);
        for part in &entry.parts {
            match part {
                TemplatePart::Literal(lit) => text.push_str(lit),
                TemplatePart::Placeholder(name) => {
                    if let Some((_, value)) = args.iter().find(|(arg, _)| *arg == name.as_ref()) {
                        let _ = write!(text, "{value}");
                    } else {
                        text.push('{');
                        text.push_str(name);
                        text.push('}');
                    }
                }
            }
        }
        text
    }
}

/// Replaces each `{name}` placeholder in `template` with the matching argument in a single pass.
pub(crate) fn format_template(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut text = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        text.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        let argument = rest.find('}').and_then(|end| {
            let name = &rest[..end];
            let (_, value) = args.iter().find(|(arg, _)| *arg == name)?;
            Some((end, value))
        });
        match argument {
            Some((end, value)) => {
                let _ = write!(text, "{value}");
                rest = &rest[end + 1..];
            }
            None => text.push('{'),
        }
    }
    text.push_str(rest);
    text
}

/// Returns the first `{name}` placeholder in `text` that is not in `allowed`.
pub(crate) fn unknown_placeholder<'a>(text: &'a str, allowed: &[&str]) -> Option<&'a str> {
    placeholders(text)
        .into_iter()
        .find(|name| !allowed.contains(name))
}

#[cfg(test)]
impl Messages {
    pub(crate) fn bundled(locale: &str) -> Self {
        let (_, contents) = BUNDLED.iter().find(|(name, _)| *name == locale).unwrap();
        Self::from_raw(flatten(&toml::from_str(contents).unwrap()).unwrap())
    }
}

/// Loads `language.toml` and every `lang/*.toml` file, writing bundled defaults when missing or invalid.
pub(crate) fn load(directory: &Path) -> Result<()> {
    let languages = Languages::load(directory)?;
    *LANGUAGES.lock().expect("languages lock") = Some(languages);
    Ok(())
}

/// Returns messages in the player's client language, or English if no file matches it.
pub(crate) fn for_player(player: &Player) -> Arc<Messages> {
    let locale = player.get_locale();
    select(Some(&locale))
}

/// Returns messages for a player sender, or in the server default language otherwise.
pub(crate) fn for_sender(sender: &CommandSender) -> Arc<Messages> {
    let locale = sender.as_player().map(|player| player.get_locale());
    select(locale.as_deref())
}

pub(crate) fn server_default() -> Arc<Messages> {
    select(None)
}

fn select(locale: Option<&str>) -> Arc<Messages> {
    LANGUAGES
        .lock()
        .expect("languages lock")
        .as_ref()
        .map(|languages| Arc::clone(languages.select(locale)))
        .unwrap_or_default()
}

impl Languages {
    fn load(directory: &Path) -> Result<Self> {
        let lang_directory = directory.join("lang");
        fs::create_dir_all(&lang_directory)
            .map_err(|error| format!("Cannot create {}: {error}", lang_directory.display()))?;

        let mut bundled = HashMap::new();
        for &(locale, contents) in BUNDLED {
            let table = toml::from_str(contents)
                .map_err(|error| format!("Cannot parse bundled {locale} messages: {error}"))?;
            bundled.insert(locale, flatten(&table)?);
        }
        let reference = bundled
            .get(FALLBACK_LOCALE)
            .ok_or("Bundled English messages are missing")?;

        let mut by_locale = FxHashMap::default();
        for &(locale, contents) in BUNDLED {
            let path = lang_directory.join(format!("{locale}.toml"));
            let base = &bundled[locale];
            let messages = config::load(&path, contents, |table: Table| {
                merge(base, reference, &table)
            })?;
            by_locale.insert(locale.to_owned(), Arc::new(messages));
        }

        let entries = fs::read_dir(&lang_directory)
            .map_err(|error| format!("Cannot read {}: {error}", lang_directory.display()))?;
        for entry in entries {
            let path = entry
                .map_err(|error| format!("Cannot read {}: {error}", lang_directory.display()))?
                .path();
            let locale = match path.file_stem().and_then(|stem| stem.to_str()) {
                Some(stem) if path.extension().is_some_and(|ext| ext == "toml") => normalize(stem),
                _ => continue,
            };
            if bundled.contains_key(locale.as_str()) {
                continue;
            }
            let contents = match fs::read_to_string(&path) {
                Ok(contents) => contents,
                Err(error) if error.kind() == ErrorKind::InvalidData => {
                    tracing::error!(
                        path = %path.display(),
                        %error,
                        "Invalid custom language file, skipping"
                    );
                    continue;
                }
                Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
            };
            let messages = toml::from_str::<Table>(&contents)
                .map_err(|error| error.to_string())
                .and_then(|table| merge(reference, reference, &table));
            match messages {
                Ok(messages) => {
                    by_locale.insert(locale, Arc::new(messages));
                }
                Err(error) => {
                    tracing::error!(
                        path = %path.display(),
                        %error,
                        "Invalid custom language file, skipping"
                    );
                }
            }
        }

        let config_path = directory.join("language.toml");
        let default = config::load(&config_path, DEFAULT_CONFIG, |config: LanguageConfig| {
            by_locale
                .get(&normalize(&config.default))
                .cloned()
                .ok_or_else(|| {
                    format!(
                        "default language {:?} has no file in {}",
                        config.default,
                        lang_directory.display()
                    )
                })
        })?;
        let fallback = by_locale
            .get(FALLBACK_LOCALE)
            .cloned()
            .ok_or("English messages are missing")?;
        Ok(Self {
            by_locale,
            default,
            fallback,
        })
    }

    fn select(&self, locale: Option<&str>) -> &Arc<Messages> {
        let Some(locale) = locale.filter(|locale| !locale.is_empty()) else {
            return &self.default;
        };
        if let Some(messages) = self.by_locale.get(locale) {
            return messages;
        }
        if locale.is_ascii() && locale.len() <= 32 {
            let mut buf = [0u8; 32];
            for (slot, byte) in buf.iter_mut().zip(locale.bytes()) {
                *slot = match byte {
                    b'-' => b'_',
                    b => b.to_ascii_lowercase(),
                };
            }
            if let Ok(normalized) = std::str::from_utf8(&buf[..locale.len()]) {
                return self.by_locale.get(normalized).unwrap_or(&self.fallback);
            }
        }
        self.by_locale
            .get(&normalize(locale))
            .unwrap_or(&self.fallback)
    }
}

/// Overlays a language file on `base`, rejecting keys and placeholders that English does not define.
fn merge(
    base: &FxHashMap<String, String>,
    reference: &FxHashMap<String, String>,
    table: &Table,
) -> Result<Messages> {
    let mut messages = base.clone();
    for (key, text) in flatten(table)? {
        let expected = reference
            .get(&key)
            .ok_or_else(|| format!("unknown key `{key}`"))?;
        let allowed: Vec<_> = placeholders(expected).into_iter().collect();
        if let Some(name) = unknown_placeholder(&text, &allowed) {
            return Err(format!("`{key}` uses unknown placeholder {{{name}}}"));
        }
        messages.insert(key, text);
    }
    Ok(Messages::from_raw(messages))
}

/// Converts nested TOML tables into dotted message keys.
fn flatten(table: &Table) -> Result<FxHashMap<String, String>> {
    fn visit(prefix: &str, table: &Table, messages: &mut FxHashMap<String, String>) -> Result<()> {
        for (key, value) in table {
            let key = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{prefix}.{key}")
            };
            match value {
                Value::String(text) => {
                    messages.insert(key, text.clone());
                }
                Value::Table(table) => visit(&key, table, messages)?,
                _ => return Err(format!("`{key}` must be a string")),
            }
        }
        Ok(())
    }

    let mut messages = FxHashMap::default();
    visit("", table, &mut messages)?;
    Ok(messages)
}

fn placeholders(text: &str) -> HashSet<&str> {
    text.split('{')
        .skip(1)
        .filter_map(|part| part.split_once('}').map(|(name, _)| name))
        .collect()
}

/// Matches client locales such as `en_US` or `en-us` to file names such as `en_us`.
fn normalize(locale: &str) -> String {
    locale.to_ascii_lowercase().replace('-', "_")
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::abilities::ability_manager::AbilityId;
    use crate::settings::SettingId;
    use crate::skills::skill_manager::{ChildSkillType, SkillType};

    #[test]
    fn bundled_languages_define_the_same_keys_and_placeholders() {
        let english = Messages::bundled(FALLBACK_LOCALE).0;
        let chinese = Messages::bundled("zh_cn").0;
        let mut keys = english.keys().collect::<Vec<_>>();
        keys.sort();
        let mut chinese_keys = chinese.keys().collect::<Vec<_>>();
        chinese_keys.sort();
        assert_eq!(keys, chinese_keys);
        for key in keys {
            assert_eq!(
                placeholders(&english[key].raw),
                placeholders(&chinese[key].raw),
                "{key}"
            );
        }
        for key in [
            SkillType::Mining.name_key(),
            SkillType::Axes.name_key(),
            SkillType::Unarmed.name_key(),
            SkillType::Swords.name_key(),
            SkillType::Maces.name_key(),
            SkillType::Spears.name_key(),
            SkillType::Forging.name_key(),
            SkillType::Acrobatics.name_key(),
            SkillType::Woodcutting.name_key(),
            SkillType::Herbalism.name_key(),
            SkillType::Excavation.name_key(),
            SkillType::Alchemy.name_key(),
            SkillType::Taming.name_key(),
            SkillType::Archery.name_key(),
            SkillType::Crossbows.name_key(),
            SkillType::Tridents.name_key(),
            ChildSkillType::Salvage.name_key(),
            ChildSkillType::Smelting.name_key(),
            "forging.window_title",
            "forging.button_ready",
            "forging.button_invalid",
            "salvage.window_title",
            "salvage.button_ready",
            "salvage.button_invalid",
            "salvage.button_level_too_low",
            "salvage.button_damaged_locked",
            "salvage.button_too_damaged",
            "salvage.button_output_full",
            "salvage.items_dropped",
            "announcement.level_milestone",
            AbilityId::SuperBreaker.name_key(),
            AbilityId::Berserk.name_key(),
            AbilityId::TreeFeller.name_key(),
            AbilityId::GreenTerra.name_key(),
            AbilityId::GigaDrillBreaker.name_key(),
            "herbalism.green_thumb_failed",
            "herbalism.shroom_thumb_failed",
            "herbalism.hylian_luck_found",
            "excavation.treasure_found",
            "settings.title",
            "settings.usage_label",
            "settings.current_label",
            "settings.click_to_set",
            "settings.updated",
            "command.description.settings",
            "command.error.no_permission",
            "command.error.invalid_setting_value",
            "command.error.settings_failed",
        ] {
            assert!(english.contains_key(key), "{key}");
        }
        for setting in SettingId::ALL {
            assert!(
                english.contains_key(setting.description_key()),
                "{}",
                setting.description_key()
            );
        }
    }

    #[test]
    fn formats_each_placeholder_once() {
        let messages = Messages::from_raw(FxHashMap::from_iter([(
            "greeting".to_owned(),
            "{name} has {count} {unknown}".to_owned(),
        )]));
        let text = messages.format("greeting", &[("name", &"{count}"), ("count", &3)]);
        assert_eq!(text, "{count} has 3 {unknown}");
        assert_eq!(messages.format("missing", &[]), "missing");
    }

    #[test]
    fn loads_language_files_and_selects_by_locale() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let directory = std::env::temp_dir().join(format!(
            "rummo-i18n-{}-{}",
            std::process::id(),
            timestamp.as_nanos()
        ));
        let lang = directory.join("lang");
        fs::create_dir_all(&lang).unwrap();
        fs::write(lang.join("zh_cn.toml"), "[skill]\nmining = \"采矿\"\n").unwrap();
        fs::write(lang.join("ja_jp.toml"), "[skill]\nmining = \"採掘\"\n").unwrap();

        let languages = Languages::load(&directory).unwrap();
        assert_eq!(
            fs::read_to_string(lang.join("en_us.toml")).unwrap(),
            BUNDLED[0].1
        );
        let text = |locale| {
            languages
                .select(locale)
                .text(SkillType::Mining.name_key())
                .to_owned()
        };
        assert_eq!(text(Some("zh_CN")), "采矿");
        assert_eq!(text(Some("ja-jp")), "採掘");
        assert_eq!(text(Some("fr_fr")), "Mining");
        assert_eq!(text(Some("")), "采矿");
        assert_eq!(text(None), "采矿");
        assert_eq!(languages.select(Some("zh_cn")).text("skill.axes"), "斧技");
        assert_eq!(languages.select(Some("ja_jp")).text("skill.axes"), "Axes");

        let reference: FxHashMap<String, String> = Messages::bundled(FALLBACK_LOCALE)
            .0
            .into_iter()
            .map(|(k, v)| (k, v.raw))
            .collect();
        for (contents, error) in [
            ("[skill]\nfishing = \"x\"\n", "unknown key `skill.fishing`"),
            (
                "[skill]\nmining = \"{level}\"\n",
                "unknown placeholder {level}",
            ),
            ("[skill]\nmining = 1\n", "`skill.mining` must be a string"),
        ] {
            let table: Table = toml::from_str(contents).unwrap();
            let message = merge(&reference, &reference, &table).unwrap_err();
            assert!(message.contains(error), "{message}");

            fs::write(lang.join("ja_jp.toml"), contents).unwrap();
            let languages = Languages::load(&directory).unwrap();
            assert_eq!(
                languages.select(Some("ja_jp")).text("skill.mining"),
                "Mining"
            );
            assert_eq!(
                fs::read_to_string(lang.join("ja_jp.toml")).unwrap(),
                contents
            );

            fs::write(lang.join("zh_cn.toml"), contents).unwrap();
            let languages = Languages::load(&directory).unwrap();
            assert_eq!(languages.select(Some("zh_cn")).text("skill.axes"), "斧技");
            assert_eq!(
                fs::read_to_string(lang.join("zh_cn.toml")).unwrap(),
                BUNDLED[1].1
            );
        }
        fs::remove_file(lang.join("ja_jp.toml")).unwrap();
        for invalid_config in ["default = \"fr_fr\"\n", "unknown = true\n"] {
            fs::write(directory.join("language.toml"), invalid_config).unwrap();
            let languages = Languages::load(&directory).unwrap();
            assert_eq!(languages.select(None).text("skill.axes"), "斧技");
            assert_eq!(
                fs::read_to_string(directory.join("language.toml")).unwrap(),
                DEFAULT_CONFIG
            );
        }

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_i18n_select_and_format() {
        use std::hint::black_box;
        use std::time::Instant;

        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let directory = std::env::temp_dir().join(format!(
            "rummo-i18n-bench-{}-{}",
            std::process::id(),
            timestamp.as_nanos()
        ));
        let languages = Languages::load(&directory).unwrap();
        let locales = ["zh_CN", "en_US", "en-us", "zh-cn", "fr_FR"];

        let start = Instant::now();
        let mut total_len = 0usize;
        for i in 0u32..50_000 {
            let locale = locales[(i as usize) % locales.len()];
            let messages = languages.select(Some(locale));
            let name = messages.text(SkillType::Mining.name_key());
            let level = (i % 100) + 1;
            let exp = i % 2400;
            let formatted = messages.format(
                "bossbar.progress",
                &[
                    ("skill", &name),
                    ("level", &level),
                    ("experience", &exp),
                    ("required", &2400u32),
                ],
            );
            total_len += formatted.len();
        }
        black_box(total_len);
        println!("[BENCH] i18n_50k_select+format: {:?}", start.elapsed());
        fs::remove_dir_all(directory).unwrap();
    }
}
