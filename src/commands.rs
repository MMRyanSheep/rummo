use std::sync::Arc;

use pumpkin_plugin_api::command::{
    Arg, ArgumentType, Command, CommandError, CommandNode, CommandSender, ConsumedArgs,
};
use pumpkin_plugin_api::command_wit::Number;
use pumpkin_plugin_api::commands::CommandHandler;
use pumpkin_plugin_api::common::RgbColor;
use pumpkin_plugin_api::permission::{Permission, PermissionDefault, PermissionLevel};
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::{Context, Player, Result, Server};

use crate::i18n::{self, Messages};
use crate::settings::{SettingId, SettingValue, SettingValueKind, SettingsManager};
use crate::skills::skill_manager::{
    ChildSkillType, SkillInfo, SkillManager, SkillType, player_uuid,
};
use crate::state::PluginState;
use crate::ui::bossbar_manager::BossBarManager;
use crate::ui::settings_panel;
use crate::ui::skill_panel;

use super::{AUTHORS, VERSION};

const RUMMO_PERMISSION: &str = "rummo:command.rummo";
const SETTINGS_PERMISSION: &str = "rummo:commands.settings";
const SET_EXP_PERMISSION: &str = "rummo:commands.setexp";
const SET_LEVEL_PERMISSION: &str = "rummo:commands.setlevel";
const ADD_EXP_PERMISSION: &str = "rummo:commands.addexp";
const ADD_LEVEL_PERMISSION: &str = "rummo:commands.addlevel";
const MINING_PERMISSION: &str = "rummo:commands.mining";
const WOODCUTTING_PERMISSION: &str = "rummo:commands.woodcutting";
const HERBALISM_PERMISSION: &str = "rummo:commands.herbalism";
const EXCAVATION_PERMISSION: &str = "rummo:commands.excavation";
const AXES_PERMISSION: &str = "rummo:commands.axes";
const SWORDS_PERMISSION: &str = "rummo:commands.swords";
const MACES_PERMISSION: &str = "rummo:commands.maces";
const SPEARS_PERMISSION: &str = "rummo:commands.spears";
const UNARMED_PERMISSION: &str = "rummo:commands.unarmed";
const ACROBATICS_PERMISSION: &str = "rummo:commands.acrobatics";
const FORGING_PERMISSION: &str = "rummo:commands.forging";
const ALCHEMY_PERMISSION: &str = "rummo:commands.alchemy";
const TAMING_PERMISSION: &str = "rummo:commands.taming";
const ARCHERY_PERMISSION: &str = "rummo:commands.archery";
const CROSSBOWS_PERMISSION: &str = "rummo:commands.crossbows";
const TRIDENTS_PERMISSION: &str = "rummo:commands.tridents";
const SALVAGE_PERMISSION: &str = "rummo:commands.salvage";
const SMELTING_PERMISSION: &str = "rummo:commands.smelting";

fn admin_commands(max_level: u32) -> [EditSkill; 4] {
    [
        EditSkill {
            name: "setexp",
            permission: SET_EXP_PERMISSION,
            description_key: "command.description.setexp",
            argument: "exp",
            minimum: 0,
            maximum: u32::MAX,
            update: SkillManager::set_exp,
        },
        EditSkill {
            name: "setlevel",
            permission: SET_LEVEL_PERMISSION,
            description_key: "command.description.setlevel",
            argument: "level",
            minimum: 1,
            maximum: max_level,
            update: SkillManager::set_level,
        },
        EditSkill {
            name: "addexp",
            permission: ADD_EXP_PERMISSION,
            description_key: "command.description.addexp",
            argument: "exp",
            minimum: 0,
            maximum: u32::MAX,
            update: SkillManager::add_exp,
        },
        EditSkill {
            name: "addlevel",
            permission: ADD_LEVEL_PERMISSION,
            description_key: "command.description.addlevel",
            argument: "level",
            minimum: 0,
            maximum: max_level,
            update: SkillManager::add_level,
        },
    ]
}
const SKILL_COMMANDS: &[(SkillType, &str)] = &[
    (SkillType::Mining, MINING_PERMISSION),
    (SkillType::Woodcutting, WOODCUTTING_PERMISSION),
    (SkillType::Herbalism, HERBALISM_PERMISSION),
    (SkillType::Excavation, EXCAVATION_PERMISSION),
    (SkillType::Axes, AXES_PERMISSION),
    (SkillType::Swords, SWORDS_PERMISSION),
    (SkillType::Maces, MACES_PERMISSION),
    (SkillType::Spears, SPEARS_PERMISSION),
    (SkillType::Unarmed, UNARMED_PERMISSION),
    (SkillType::Acrobatics, ACROBATICS_PERMISSION),
    (SkillType::Forging, FORGING_PERMISSION),
    (SkillType::Alchemy, ALCHEMY_PERMISSION),
    (SkillType::Taming, TAMING_PERMISSION),
    (SkillType::Archery, ARCHERY_PERMISSION),
    (SkillType::Crossbows, CROSSBOWS_PERMISSION),
    (SkillType::Tridents, TRIDENTS_PERMISSION),
];
const CHILD_SKILL_COMMANDS: &[(ChildSkillType, &str)] = &[
    (ChildSkillType::Salvage, SALVAGE_PERMISSION),
    (ChildSkillType::Smelting, SMELTING_PERMISSION),
];

const BANNER: &str = r"
██████╗ ██╗   ██╗███╗   ███╗███╗   ███╗ ██████╗ 
██╔══██╗██║   ██║████╗ ████║████╗ ████║██╔═══██╗
██████╔╝██║   ██║██╔████╔██║██╔████╔██║██║   ██║
██╔══██╗██║   ██║██║╚██╔╝██║██║╚██╔╝██║██║   ██║
██║  ██║╚██████╔╝██║ ╚═╝ ██║██║ ╚═╝ ██║╚██████╔╝
╚═╝  ╚═╝ ╚═════╝ ╚═╝     ╚═╝╚═╝     ╚═╝ ╚═════╝ 
░░░░░░   ░░░░░   ░░      ░░ ░░      ░░  ░░░░░";

pub(super) async fn register(
    context: &Context,
    max_level: u32,
    state: Arc<PluginState>,
) -> Result<()> {
    let messages = i18n::server_default();
    let description = messages.text("command.description.rummo");
    register_permission(
        context,
        SETTINGS_PERMISSION,
        messages.text("command.description.settings"),
        PermissionDefault::Allow,
    )?;
    let skill_choices = editable_skill_choices();
    let mut rummo = Command::new(&["rummo".into()], description)
        .execute(ShowInfo)
        .then(CommandNode::literal("help").execute(ShowHelp(max_level)))
        .then(settings_command_node(Arc::clone(&state)));

    for command in admin_commands(max_level) {
        register_permission(
            context,
            command.permission,
            messages.text(command.description_key),
            PermissionDefault::Op(PermissionLevel::Two),
        )?;
        rummo = rummo.then(command.node(&skill_choices)?);
    }
    register_permission(
        context,
        RUMMO_PERMISSION,
        description,
        PermissionDefault::Allow,
    )?;
    register_command(context, "rummo", rummo, RUMMO_PERMISSION).await?;

    for &(skill, permission) in SKILL_COMMANDS {
        let description = skill_description(&messages, skill);
        register_permission(context, permission, &description, PermissionDefault::Allow)?;
        let command = Command::new(&[skill.id().into()], &description).execute(ShowSkill {
            skill,
            state: Arc::clone(&state),
        });
        register_command(context, skill.id(), command, permission).await?;
    }
    for &(child, permission) in CHILD_SKILL_COMMANDS {
        let description = child_skill_description(&messages, child);
        register_permission(context, permission, &description, PermissionDefault::Allow)?;
        let command = Command::new(&[child.id().into()], &description).execute(ShowChildSkill {
            child,
            state: Arc::clone(&state),
        });
        register_command(context, child.id(), command, permission).await?;
    }
    Ok(())
}

async fn register_command(
    context: &Context,
    name: &str,
    command: Command,
    permission: &str,
) -> Result<()> {
    context
        .try_register_command(command, permission.to_owned())
        .await
        .map_err(|error| format!("Failed to register command '/{name}': {error}"))
}

fn editable_skill_choices() -> Vec<String> {
    SkillType::ALL
        .iter()
        .map(|skill| skill.id().to_owned())
        .collect()
}

fn register_permission(
    context: &Context,
    node: &str,
    description: &str,
    default: PermissionDefault,
) -> Result<()> {
    context.register_permission(&Permission {
        node: node.into(),
        description: description.into(),
        default,
        children: Vec::new(),
    })
}

#[derive(Clone, Copy)]
struct EditSkill {
    name: &'static str,
    permission: &'static str,
    description_key: &'static str,
    argument: &'static str,
    minimum: u32,
    maximum: u32,
    update: fn(&Player, SkillType, u32) -> Result<SkillInfo>,
}

impl EditSkill {
    fn node(self, skill_choices: &[String]) -> Result<CommandNode> {
        let value = CommandNode::argument(
            self.argument,
            &ArgumentType::Long((Some(i64::from(self.minimum)), Some(i64::from(self.maximum)))),
        )
        .execute(self);
        let skill = CommandNode::choices("skill", skill_choices)?.then(value);
        let player = CommandNode::argument("Player", &ArgumentType::Players).then(skill);
        Ok(CommandNode::literal(self.name)
            .require_permission(self.permission)
            .then(player))
    }
}

impl CommandHandler for EditSkill {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let messages = i18n::for_sender(&sender);

        let player = match args.get_value("Player") {
            Arg::Players(mut players) if players.len() == 1 => players.pop(),
            _ => None,
        }
        .ok_or_else(|| command_failure(messages.text("command.error.player")))?;
        let Arg::Simple(skill_id) = args.get_value("skill") else {
            return Err(command_failure(messages.text("command.error.skill_id")));
        };
        let skill = match SkillType::from_id(&skill_id) {
            Some(skill) => skill,
            None => {
                if let Some(child) = ChildSkillType::from_id(&skill_id) {
                    return Err(command_failure(&messages.format(
                        "command.error.child_skill",
                        &[("skill", &messages.text(child.name_key()))],
                    )));
                }
                return Err(command_failure(
                    &messages.format("command.error.unknown_skill", &[("skill", &skill_id)]),
                ));
            }
        };
        let value = match args.get_value(self.argument) {
            Arg::Num(Ok(Number::Int64(value)))
                if (i64::from(self.minimum)..=i64::from(self.maximum)).contains(&value) =>
            {
                value as u32
            }
            _ => {
                return Err(command_failure(&messages.format(
                    "command.error.range",
                    &[("min", &self.minimum), ("max", &self.maximum)],
                )));
            }
        };

        let name = player.get_name();
        let info =
            (self.update)(&player, skill, value).map_err(|error| skill_error(&messages, error))?;
        sender.send_message(TextComponent::text(&messages.format(
            "command.updated",
            &[
                ("player", &name),
                ("details", &skill_details(&messages, skill, info)),
            ],
        )));
        Ok(0)
    }
}

struct ShowSkill {
    skill: SkillType,
    state: Arc<PluginState>,
}

impl CommandHandler for ShowSkill {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Some(player) = sender.as_player() else {
            let messages = i18n::server_default();
            return Err(command_failure(messages.text("command.error.player_only")));
        };
        let messages = i18n::for_player(&player);
        let info = SkillManager::get_skill(&player, self.skill)
            .map_err(|error| skill_error(&messages, error))?;
        let panel = skill_panel::build_skill_panel(
            &messages,
            self.skill,
            info,
            &self.state.panel_context(),
        );
        skill_panel::send_skill_panel(&sender, &panel);
        Ok(0)
    }
}

fn skill_description(messages: &Messages, skill: SkillType) -> String {
    messages.format(
        "command.description.skill",
        &[("skill", &messages.text(skill.name_key()))],
    )
}

struct ShowChildSkill {
    child: ChildSkillType,
    state: Arc<PluginState>,
}

impl CommandHandler for ShowChildSkill {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Some(player) = sender.as_player() else {
            let messages = i18n::server_default();
            return Err(command_failure(messages.text("command.error.player_only")));
        };
        let messages = i18n::for_player(&player);
        let info = SkillManager::get_child_skill(&player, self.child)
            .map_err(|error| skill_error(&messages, error))?;
        let panel = skill_panel::build_child_skill_panel(
            &messages,
            self.child,
            &info,
            &self.state.panel_context(),
        );
        skill_panel::send_skill_panel(&sender, &panel);
        Ok(0)
    }
}

fn child_skill_description(messages: &Messages, child: ChildSkillType) -> String {
    messages.format(
        "command.description.skill",
        &[("skill", &messages.text(child.name_key()))],
    )
}

fn skill_details(messages: &Messages, skill: SkillType, info: SkillInfo) -> String {
    let name = messages.text(skill.name_key());
    let SkillInfo {
        level,
        experience,
        required_experience,
        ..
    } = info;
    match required_experience {
        Some(required) => messages.format(
            "skill.details",
            &[
                ("skill", &name),
                ("level", &level),
                ("experience", &experience),
                ("required", &required),
            ],
        ),
        None => messages.format(
            "skill.details_max",
            &[
                ("skill", &name),
                ("level", &level),
                ("experience", &experience),
            ],
        ),
    }
}

fn command_failure(message: &str) -> CommandError {
    CommandError::CommandFailed(TextComponent::text(message))
}

fn skill_error(messages: &Messages, error: String) -> CommandError {
    tracing::error!(%error, "Skill command failed");
    command_failure(messages.text("command.error.skill_failed"))
}

fn settings_error(messages: &Messages, error: String) -> CommandError {
    tracing::error!(%error, "Settings command failed");
    command_failure(messages.text("command.error.settings_failed"))
}

fn settings_command_node(state: Arc<PluginState>) -> CommandNode {
    let mut settings = CommandNode::literal("settings")
        .require_permission(SETTINGS_PERMISSION)
        .execute(ListSettings);
    for setting in SettingId::ALL {
        let value_node = match setting.value_kind() {
            SettingValueKind::Bool => {
                CommandNode::argument("value", &ArgumentType::Bool).execute(SetSetting {
                    setting,
                    state: Arc::clone(&state),
                })
            }
        };
        let setting_node = CommandNode::literal(setting.id())
            .execute(ShowSetting { setting })
            .then(value_node);
        settings = settings.then(setting_node);
    }
    settings
}

fn require_settings_player(
    sender: &CommandSender,
) -> Result<(Player, Arc<Messages>), CommandError> {
    let Some(player) = sender.as_player() else {
        let messages = i18n::server_default();
        return Err(command_failure(messages.text("command.error.player_only")));
    };
    let messages = i18n::for_player(&player);
    Ok((player, messages))
}

struct ListSettings;

impl CommandHandler for ListSettings {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let (player, messages) = require_settings_player(&sender)?;
        let settings = SettingsManager::get_all_for_uuid(player_uuid(&player))
            .map_err(|error| settings_error(&messages, error))?;
        let panel = settings_panel::build_settings_list(&messages, &settings);
        settings_panel::send_settings_panel(&sender, &panel);
        Ok(0)
    }
}

struct ShowSetting {
    setting: SettingId,
}

impl CommandHandler for ShowSetting {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let (player, messages) = require_settings_player(&sender)?;
        let current = SettingsManager::get_for_uuid(player_uuid(&player), self.setting)
            .map_err(|error| settings_error(&messages, error))?;
        let panel = settings_panel::build_setting_detail(&messages, self.setting, current);
        settings_panel::send_settings_panel(&sender, &panel);
        Ok(0)
    }
}

struct SetSetting {
    setting: SettingId,
    state: Arc<PluginState>,
}

impl CommandHandler for SetSetting {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let (player, messages) = require_settings_player(&sender)?;
        let value = match self.setting.value_kind() {
            SettingValueKind::Bool => match args.get_value("value") {
                Arg::Bool(value) => SettingValue::Bool(value),
                _ => {
                    return Err(command_failure(&messages.format(
                        "command.error.invalid_setting_value",
                        &[
                            ("setting", &self.setting.id()),
                            ("expected", &self.setting.value_kind().usage_syntax()),
                        ],
                    )));
                }
            },
        };
        let uuid = player_uuid(&player);
        SettingsManager::set_for_uuid(uuid, self.setting, value)
            .map_err(|error| settings_error(&messages, error))?;
        apply_setting_effect(self.setting, value, uuid, &self.state.boss_bars).await;
        sender.send_message(TextComponent::text(&messages.format(
            "settings.updated",
            &[("setting", &self.setting.id()), ("value", &value.as_str())],
        )));
        Ok(0)
    }
}

async fn apply_setting_effect(
    setting: SettingId,
    value: SettingValue,
    uuid: u128,
    boss_bars: &BossBarManager,
) {
    match setting {
        SettingId::ShowBossBar => {
            if let Some(enabled) = value.as_bool() {
                boss_bars.set_player_enabled_uuid(uuid, enabled).await;
            }
        }
    }
}

struct ShowInfo;

impl CommandHandler for ShowInfo {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let banner = TextComponent::text(BANNER).color_rgb(RgbColor {
            r: 255,
            g: 165,
            b: 0,
        });
        let info = i18n::for_sender(&sender).format(
            "command.info",
            &[
                ("authors", &AUTHORS.replace(':', ", ")),
                ("version", &VERSION),
            ],
        );
        let message = TextComponent::text("")
            .add_child(banner)
            .add_text(&format!("\n{info}"));
        sender.send_message(message);
        Ok(0)
    }
}

struct ShowHelp(u32);

impl CommandHandler for ShowHelp {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let messages = i18n::for_sender(&sender);
        let is_player = sender.is_player();
        sender.send_message(TextComponent::text(&format!(
            "/rummo help — {}",
            messages.text("command.help"),
        )));
        if is_player {
            if sender.has_permission(SETTINGS_PERMISSION.to_owned()).await {
                sender.send_message(TextComponent::text(&format!(
                    "/rummo settings — {}",
                    messages.text("command.description.settings"),
                )));
            }
            for &(skill, permission) in SKILL_COMMANDS {
                if sender.has_permission(permission.to_owned()).await {
                    sender.send_message(TextComponent::text(&format!(
                        "/{} — {}",
                        skill.id(),
                        skill_description(&messages, skill),
                    )));
                }
            }
            for &(child, permission) in CHILD_SKILL_COMMANDS {
                if sender.has_permission(permission.to_owned()).await {
                    sender.send_message(TextComponent::text(&format!(
                        "/{} — {}",
                        child.id(),
                        child_skill_description(&messages, child),
                    )));
                }
            }
        }
        for command in admin_commands(self.0) {
            if sender.has_permission(command.permission.to_owned()).await {
                sender.send_message(TextComponent::text(&format!(
                    "/rummo {} <Player> <skill> <{}> — {}",
                    command.name,
                    command.argument,
                    messages.text(command.description_key),
                )));
            }
        }
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_every_skill_with_matching_permission_node() {
        let all_skills = [
            SkillType::Mining,
            SkillType::Woodcutting,
            SkillType::Herbalism,
            SkillType::Excavation,
            SkillType::Axes,
            SkillType::Swords,
            SkillType::Maces,
            SkillType::Spears,
            SkillType::Unarmed,
            SkillType::Acrobatics,
            SkillType::Forging,
            SkillType::Alchemy,
            SkillType::Taming,
            SkillType::Archery,
            SkillType::Crossbows,
            SkillType::Tridents,
        ];
        // Compile-time check so adding a SkillType reminds us to register its command.
        for skill in all_skills {
            match skill {
                SkillType::Mining
                | SkillType::Woodcutting
                | SkillType::Herbalism
                | SkillType::Excavation
                | SkillType::Axes
                | SkillType::Swords
                | SkillType::Maces
                | SkillType::Spears
                | SkillType::Unarmed
                | SkillType::Acrobatics
                | SkillType::Forging
                | SkillType::Alchemy
                | SkillType::Taming
                | SkillType::Archery
                | SkillType::Crossbows
                | SkillType::Tridents => {}
            }
            let permission = SKILL_COMMANDS
                .iter()
                .find_map(|&(registered, node)| (registered == skill).then_some(node))
                .unwrap();
            assert_eq!(permission, format!("rummo:commands.{}", skill.id()));
        }
        assert_eq!(SKILL_COMMANDS.len(), all_skills.len());
    }

    #[test]
    fn registers_every_child_skill_with_matching_permission_node() {
        for child in ChildSkillType::ALL {
            match child {
                ChildSkillType::Salvage | ChildSkillType::Smelting => {}
            }
            let permission = CHILD_SKILL_COMMANDS
                .iter()
                .find_map(|&(registered, node)| (registered == child).then_some(node))
                .unwrap();
            assert_eq!(permission, format!("rummo:commands.{}", child.id()));
        }
        assert_eq!(CHILD_SKILL_COMMANDS.len(), ChildSkillType::COUNT);
    }

    #[test]
    fn editable_skill_choices_cover_all_parent_skills_only() {
        let choices = editable_skill_choices();
        assert_eq!(choices.len(), SkillType::ALL.len());
        for skill in SkillType::ALL {
            let id = skill.id();
            assert_eq!(
                choices
                    .iter()
                    .filter(|choice| choice.as_str() == id)
                    .count(),
                1,
                "expected exact single choice for {id}"
            );
            assert!(
                !id.is_empty()
                    && id
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | '+')),
                "skill choice {id} must be a valid unquoted command word"
            );
        }
        for child in ChildSkillType::ALL {
            assert!(
                !choices.iter().any(|choice| choice == child.id()),
                "child skill {} must not be editable via admin commands",
                child.id()
            );
        }
    }
}
