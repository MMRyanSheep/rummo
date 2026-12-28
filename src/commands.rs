use pumpkin_plugin_api::command::{
    Arg, ArgumentType, Command, CommandError, CommandNode, CommandSender, ConsumedArgs, StringType,
};
use pumpkin_plugin_api::command_wit::{Number, PermissionLevel as CommandPermissionLevel};
use pumpkin_plugin_api::commands::CommandHandler;
use pumpkin_plugin_api::common::RgbColor;
use pumpkin_plugin_api::permission::{Permission, PermissionDefault, PermissionLevel};
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::{Context, Player, Result, Server};

use crate::i18n::{self, Messages};
use crate::skills::skill_manager::{ChildSkillType, SkillInfo, SkillManager, SkillType};
use crate::ui::skill_panel::{self, SkillPanelContext};

use super::{AUTHORS, VERSION};

const RUMMO_PERMISSION: &str = "rummo:command.rummo";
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
    panel_context: SkillPanelContext,
) -> Result<()> {
    let messages = i18n::server_default();
    let description = messages.text("command.description.rummo");
    let mut rummo = Command::new(&["rummo".into()], description)
        .execute(ShowInfo)
        .then(CommandNode::literal("help").execute(ShowHelp(max_level)));

    for command in admin_commands(max_level) {
        register_permission(
            context,
            command.permission,
            messages.text(command.description_key),
            PermissionDefault::Op(PermissionLevel::Two),
        )?;
        rummo = rummo.then(command.node());
    }
    register_permission(
        context,
        RUMMO_PERMISSION,
        description,
        PermissionDefault::Allow,
    )?;
    context
        .register_command(rummo, RUMMO_PERMISSION.to_owned())
        .await;

    for &(skill, permission) in SKILL_COMMANDS {
        let description = skill_description(&messages, skill);
        register_permission(context, permission, &description, PermissionDefault::Allow)?;
        let command = Command::new(&[skill.id().into()], &description).execute(ShowSkill {
            skill,
            panel_context: panel_context.clone(),
        });
        context
            .register_command(command, permission.to_owned())
            .await;
    }
    for &(child, permission) in CHILD_SKILL_COMMANDS {
        let description = child_skill_description(&messages, child);
        register_permission(context, permission, &description, PermissionDefault::Allow)?;
        let command = Command::new(&[child.id().into()], &description).execute(ShowChildSkill {
            child,
            panel_context: panel_context.clone(),
        });
        context
            .register_command(command, permission.to_owned())
            .await;
    }
    Ok(())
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
    fn node(self) -> CommandNode {
        let value = CommandNode::argument(
            self.argument,
            &ArgumentType::Long((Some(i64::from(self.minimum)), Some(i64::from(self.maximum)))),
        )
        .execute(self);
        let skill = CommandNode::argument("skill", &ArgumentType::String(StringType::SingleWord))
            .then(value);
        let player = CommandNode::argument("Player", &ArgumentType::Players).then(skill);
        CommandNode::literal(self.name).then(player)
    }

    async fn can_execute(&self, sender: &CommandSender) -> bool {
        // Pumpkin attaches permission nodes to the root command only.
        sender.has_permission_level(CommandPermissionLevel::Two)
            && sender.has_permission(self.permission.to_owned()).await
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
        if !self.can_execute(&sender).await {
            return Err(command_failure(messages.text("command.error.permission")));
        }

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
    panel_context: SkillPanelContext,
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
        let panel =
            skill_panel::build_skill_panel(&messages, self.skill, info, &self.panel_context);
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
    panel_context: SkillPanelContext,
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
        let panel =
            skill_panel::build_child_skill_panel(&messages, self.child, &info, &self.panel_context);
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
        if sender.has_permission_level(CommandPermissionLevel::Two) {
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
                | SkillType::Alchemy => {}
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
}
