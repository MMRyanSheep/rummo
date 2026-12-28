use pumpkin_plugin_api::command::CommandSender;
use pumpkin_plugin_api::common::NamedColor;
use pumpkin_plugin_api::text::TextComponent;

use crate::i18n::Messages;
use crate::settings::{PlayerSettings, SettingId, SettingValue};

const HEADER_BORDER: &str = "[]=====[]";

#[derive(Clone, Debug, Eq, PartialEq)]
struct SettingsSpan {
    text: String,
    color: Option<NamedColor>,
    bold: bool,
    click_command: Option<String>,
    hover_text: Option<String>,
}

impl SettingsSpan {
    fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            color: None,
            bold: false,
            click_command: None,
            hover_text: None,
        }
    }

    fn colored(text: impl Into<String>, color: NamedColor) -> Self {
        Self {
            text: text.into(),
            color: Some(color),
            bold: false,
            click_command: None,
            hover_text: None,
        }
    }

    fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    fn click_run_command(mut self, command: impl Into<String>) -> Self {
        self.click_command = Some(command.into());
        self
    }

    fn hover_text(mut self, text: impl Into<String>) -> Self {
        self.hover_text = Some(text.into());
        self
    }
}

/// Pure, host-independent representation of `/rummo settings` chat output.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SettingsPanel {
    lines: Vec<Vec<SettingsSpan>>,
}

/// Builds the `/rummo settings` list showing every configurable setting and its clickable options.
pub(crate) fn build_settings_list(messages: &Messages, settings: &PlayerSettings) -> SettingsPanel {
    let mut lines = Vec::with_capacity(SettingId::COUNT + 1);
    lines.push(section_header(messages.text("settings.title")));
    for setting in SettingId::ALL {
        lines.push(setting_row(messages, setting, settings.get(setting)));
    }
    SettingsPanel { lines }
}

/// Builds the `/rummo settings <setting>` view showing the description, syntax, and clickable toggles.
pub(crate) fn build_setting_detail(
    messages: &Messages,
    setting: SettingId,
    current: SettingValue,
) -> SettingsPanel {
    let description_line = vec![
        SettingsSpan::colored(setting.id(), NamedColor::Gold).bold(),
        SettingsSpan::colored(" - ", NamedColor::Gray),
        SettingsSpan::colored(messages.text(setting.description_key()), NamedColor::White),
    ];
    let usage_line = vec![
        SettingsSpan::colored(messages.text("settings.usage_label"), NamedColor::DarkAqua),
        SettingsSpan::colored(
            format!(
                "/rummo settings {} {}",
                setting.id(),
                setting.value_kind().usage_syntax()
            ),
            NamedColor::Gray,
        ),
    ];
    let mut current_line = vec![SettingsSpan::colored(
        messages.text("settings.current_label"),
        NamedColor::DarkAqua,
    )];
    append_clickable_options(&mut current_line, messages, setting, current, false);

    SettingsPanel {
        lines: vec![description_line, usage_line, current_line],
    }
}

/// Sends every line of `panel` to `sender` as styled, clickable `TextComponent` messages.
pub(crate) fn send_settings_panel(sender: &CommandSender, panel: &SettingsPanel) {
    for line in &panel.lines {
        sender.send_message(render_line(line));
    }
}

fn section_header(title: &str) -> Vec<SettingsSpan> {
    vec![
        SettingsSpan::colored(HEADER_BORDER, NamedColor::Red),
        SettingsSpan::colored(format!(" {title} "), NamedColor::Green),
        SettingsSpan::colored(HEADER_BORDER, NamedColor::Red),
    ]
}

fn setting_row(
    messages: &Messages,
    setting: SettingId,
    current: SettingValue,
) -> Vec<SettingsSpan> {
    let mut spans = vec![
        SettingsSpan::colored(setting.id(), NamedColor::Gold)
            .click_run_command(format!("/rummo settings {}", setting.id()))
            .hover_text(messages.text(setting.description_key())),
    ];
    append_clickable_options(&mut spans, messages, setting, current, true);
    spans
}

fn append_clickable_options(
    spans: &mut Vec<SettingsSpan>,
    messages: &Messages,
    setting: SettingId,
    current: SettingValue,
    leading_space: bool,
) {
    for (index, &option) in setting.value_kind().clickable_options().iter().enumerate() {
        if leading_space || index > 0 {
            spans.push(SettingsSpan::plain(" "));
        }
        let is_selected = option == current;
        let color = if is_selected {
            match option {
                SettingValue::Bool(true) => NamedColor::Green,
                SettingValue::Bool(false) => NamedColor::Red,
            }
        } else {
            NamedColor::Gray
        };
        let mut span = SettingsSpan::colored(format!("[{}]", option.as_str()), color)
            .click_run_command(format!(
                "/rummo settings {} {}",
                setting.id(),
                option.as_str()
            ))
            .hover_text(messages.format(
                "settings.click_to_set",
                &[("setting", &setting.id()), ("value", &option.as_str())],
            ));
        if is_selected {
            span = span.bold();
        }
        spans.push(span);
    }
}

fn render_line(spans: &[SettingsSpan]) -> TextComponent {
    if spans.is_empty() {
        return TextComponent::text("");
    }
    let mut root = TextComponent::text("");
    for span in spans {
        root = root.add_child(render_span(span));
    }
    root
}

fn render_span(span: &SettingsSpan) -> TextComponent {
    let mut component = TextComponent::text(&span.text);
    if let Some(color) = span.color {
        component = component.color_named(color);
    }
    if span.bold {
        component = component.bold(true);
    }
    if let Some(command) = &span.click_command {
        component = component.click_run_command(command);
    }
    if let Some(hover) = &span.hover_text {
        component = component.hover_show_text(TextComponent::text(hover));
    }
    component
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain_line(spans: &[SettingsSpan]) -> String {
        spans.iter().map(|span| span.text.as_str()).collect()
    }

    #[test]
    fn settings_list_renders_show_boss_bar_with_clickable_true_and_false() {
        let messages = Messages::bundled("en_us");
        let mut settings = PlayerSettings::default();

        let panel = build_settings_list(&messages, &settings);
        assert_eq!(panel.lines.len(), 1 + SettingId::COUNT);
        assert_eq!(plain_line(&panel.lines[0]), "[]=====[] Settings []=====[]");
        assert_eq!(plain_line(&panel.lines[1]), "showBossBar [true] [false]");

        let row = &panel.lines[1];
        assert_eq!(row[0].text, "showBossBar");
        assert_eq!(
            row[0].click_command.as_deref(),
            Some("/rummo settings showBossBar")
        );
        assert_eq!(
            row[0].hover_text.as_deref(),
            Some(messages.text(SettingId::ShowBossBar.description_key()))
        );

        let true_span = row.iter().find(|span| span.text == "[true]").unwrap();
        let false_span = row.iter().find(|span| span.text == "[false]").unwrap();
        assert_eq!(true_span.color, Some(NamedColor::Green));
        assert!(true_span.bold);
        assert_eq!(
            true_span.click_command.as_deref(),
            Some("/rummo settings showBossBar true")
        );
        assert_eq!(false_span.color, Some(NamedColor::Gray));
        assert!(!false_span.bold);
        assert_eq!(
            false_span.click_command.as_deref(),
            Some("/rummo settings showBossBar false")
        );

        settings
            .set(SettingId::ShowBossBar, SettingValue::Bool(false))
            .unwrap();
        let disabled_panel = build_settings_list(&messages, &settings);
        let disabled_row = &disabled_panel.lines[1];
        let true_span = disabled_row
            .iter()
            .find(|span| span.text == "[true]")
            .unwrap();
        let false_span = disabled_row
            .iter()
            .find(|span| span.text == "[false]")
            .unwrap();
        assert_eq!(true_span.color, Some(NamedColor::Gray));
        assert!(!true_span.bold);
        assert_eq!(false_span.color, Some(NamedColor::Red));
        assert!(false_span.bold);
    }

    #[test]
    fn setting_detail_renders_localized_description_usage_and_clickable_options() {
        let messages = Messages::bundled("zh_cn");
        let panel =
            build_setting_detail(&messages, SettingId::ShowBossBar, SettingValue::Bool(true));

        assert_eq!(panel.lines.len(), 3);
        assert_eq!(
            plain_line(&panel.lines[0]),
            format!(
                "showBossBar - {}",
                messages.text(SettingId::ShowBossBar.description_key())
            )
        );
        assert_eq!(
            plain_line(&panel.lines[1]),
            "用法: /rummo settings showBossBar <true|false>"
        );
        assert_eq!(plain_line(&panel.lines[2]), "当前: [true] [false]");

        let true_span = panel.lines[2]
            .iter()
            .find(|span| span.text == "[true]")
            .unwrap();
        let false_span = panel.lines[2]
            .iter()
            .find(|span| span.text == "[false]")
            .unwrap();
        assert_eq!(
            true_span.click_command.as_deref(),
            Some("/rummo settings showBossBar true")
        );
        assert_eq!(
            false_span.click_command.as_deref(),
            Some("/rummo settings showBossBar false")
        );
    }
}
