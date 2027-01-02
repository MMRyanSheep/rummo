use pumpkin_plugin_api::command::CommandSender;
use pumpkin_plugin_api::common::NamedColor;
use pumpkin_plugin_api::text::TextComponent;

use crate::abilities::ability_definition::AbilityDefinition;
use crate::abilities::ability_manager::AbilityId;
use crate::abilities::ability_registry::AbilityRegistry;
use crate::i18n::Messages;
use crate::skills::acrobatics;
use crate::skills::alchemy;
use crate::skills::alchemy::config::AlchemyConfig;
use crate::skills::axes;
use crate::skills::excavation::config::ExcavationConfig;
use crate::skills::forging::repair;
use crate::skills::herbalism::{self, config::HerbalismConfig};
use crate::skills::limit_break;
use crate::skills::maces;
use crate::skills::maces::config::MacesConfig;
use crate::skills::mining::MiningEffects;
use crate::skills::mining::drop_multiplier_service::DropProbabilities;
use crate::skills::salvage::{self, SalvageConfig};
use crate::skills::skill_manager::{ChildSkillInfo, ChildSkillType, SkillInfo, SkillType};
use crate::skills::smelting::{self, config::SmeltingConfig};
use crate::skills::spears;
use crate::skills::spears::config::SpearsConfig;
use crate::skills::swords;
use crate::skills::swords::config::SwordsConfig;
use crate::skills::unarmed;

const LEADING_BLANK_LINES: usize = 2;
const SUB_SKILLS_PER_ROW: usize = 3;
const TICKS_PER_SECOND: u32 = 20;
const PERCENT_SCALE: f64 = 100.0;
const HEADER_BORDER: &str = "[]=====[]";

/// Loaded skill and ability configs needed to render live stats in `/<skill>`.
#[derive(Clone, Copy)]
pub(crate) struct SkillPanelContext<'a> {
    pub(crate) mining_effects: &'a MiningEffects,
    pub(crate) herbalism_config: &'a HerbalismConfig,
    pub(crate) excavation_config: &'a ExcavationConfig,
    pub(crate) swords_config: &'a SwordsConfig,
    pub(crate) maces_config: &'a MacesConfig,
    pub(crate) spears_config: &'a SpearsConfig,
    pub(crate) alchemy_config: &'a AlchemyConfig,
    pub(crate) salvage_config: &'a SalvageConfig,
    pub(crate) smelting_config: &'a SmeltingConfig,
    pub(crate) ability_registry: &'a AbilityRegistry,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SubSkillKind {
    Passive,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "Reserved for non-super active sub-skills")
    )]
    Active,
    SuperAbility,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum SubSkillEntry {
    Locked {
        unlock_level: u32,
    },
    Unlocked {
        name: String,
        kind: SubSkillKind,
        rank: Option<u32>,
        is_max_rank: bool,
        next_upgrade_level: Option<u32>,
        description: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum StatEntry {
    KeyValue {
        label: String,
        value: String,
    },
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "Reserved for custom-formatted stat lines")
    )]
    Custom(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum SkillHeaderProgress {
    Primary {
        xp_gain: String,
        level: u32,
        experience: u32,
        required_experience: Option<u32>,
    },
    Child {
        level: u32,
        parents: Vec<(String, u32)>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct StyledSpan {
    text: String,
    color: Option<NamedColor>,
    bold: bool,
    italic: bool,
}

impl StyledSpan {
    fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            color: None,
            bold: false,
            italic: false,
        }
    }

    fn colored(text: impl Into<String>, color: NamedColor) -> Self {
        Self {
            text: text.into(),
            color: Some(color),
            bold: false,
            italic: false,
        }
    }

    fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum PanelSegment {
    Span(StyledSpan),
    HoverGroup {
        spans: Vec<StyledSpan>,
        tooltip: Vec<Vec<StyledSpan>>,
    },
}

/// Pure, host-independent representation of a rendered `/<skill>` chat panel.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SkillPanel {
    lines: Vec<Vec<PanelSegment>>,
}

/// Builds the vanilla mcMMO-style chat panel for a player's skill.
pub(crate) fn build_skill_panel(
    messages: &Messages,
    skill: SkillType,
    info: SkillInfo,
    context: &SkillPanelContext<'_>,
) -> SkillPanel {
    let title = messages.text(skill.name_key()).to_owned();
    let progress = SkillHeaderProgress::Primary {
        xp_gain: messages.text(xp_gain_key(skill)).to_owned(),
        level: info.level,
        experience: info.experience,
        required_experience: info.required_experience,
    };
    let (sub_skills, stats) = skill_sections(messages, skill, info.level, context);
    assemble_panel(messages, &title, &progress, &sub_skills, &stats)
}

/// Builds the vanilla mcMMO-style chat panel for a derived child skill.
pub(crate) fn build_child_skill_panel(
    messages: &Messages,
    child: ChildSkillType,
    info: &ChildSkillInfo,
    context: &SkillPanelContext<'_>,
) -> SkillPanel {
    let title = messages.text(child.name_key()).to_owned();
    let parents = info
        .parents
        .iter()
        .map(|&(parent, level)| (messages.text(parent.name_key()).to_owned(), level))
        .collect();
    let progress = SkillHeaderProgress::Child {
        level: info.level,
        parents,
    };
    let (sub_skills, stats) = child_skill_sections(messages, child, info.level, context);
    assemble_panel(messages, &title, &progress, &sub_skills, &stats)
}

/// Sends every line of `panel` to `sender` as styled `TextComponent` messages.
pub(crate) fn send_skill_panel(sender: &CommandSender, panel: &SkillPanel) {
    for line in &panel.lines {
        sender.send_message(render_line(line));
    }
}

fn assemble_panel(
    messages: &Messages,
    title: &str,
    progress: &SkillHeaderProgress,
    sub_skills: &[SubSkillEntry],
    stats: &[StatEntry],
) -> SkillPanel {
    let mut lines = Vec::new();
    for _ in 0..LEADING_BLANK_LINES {
        lines.push(Vec::new());
    }

    lines.push(section_header(title));
    match progress {
        SkillHeaderProgress::Primary {
            xp_gain,
            level,
            experience,
            required_experience,
        } => {
            lines.push(xp_gain_line(messages, xp_gain));
            lines.push(primary_level_line(
                messages,
                *level,
                *experience,
                *required_experience,
            ));
        }
        SkillHeaderProgress::Child { level, parents } => {
            lines.push(xp_gain_line(
                messages,
                messages.text("skill_panel.child_xp_gain"),
            ));
            lines.push(child_level_line(messages, *level, parents));
        }
    }

    if !sub_skills.is_empty() {
        lines.push(section_header(
            messages.text("skill_panel.section_sub_skills"),
        ));
        for row in sub_skills.chunks(SUB_SKILLS_PER_ROW) {
            let mut segments = Vec::with_capacity(row.len() * 2);
            for (index, entry) in row.iter().enumerate() {
                if index > 0 {
                    segments.push(PanelSegment::Span(StyledSpan::plain(" ")));
                }
                segments.push(sub_skill_segment(messages, entry));
            }
            lines.push(segments);
        }
    }

    if !stats.is_empty() {
        lines.push(section_header(messages.text("skill_panel.section_stats")));
        for stat in stats {
            lines.push(stat_line(stat));
        }
    }

    SkillPanel { lines }
}

fn section_header(title: &str) -> Vec<PanelSegment> {
    vec![
        PanelSegment::Span(StyledSpan::colored(HEADER_BORDER, NamedColor::Red)),
        PanelSegment::Span(StyledSpan::colored(format!(" {title} "), NamedColor::Green)),
        PanelSegment::Span(StyledSpan::colored(HEADER_BORDER, NamedColor::Red)),
    ]
}

fn xp_gain_line(messages: &Messages, xp_gain: &str) -> Vec<PanelSegment> {
    vec![
        PanelSegment::Span(StyledSpan::colored(
            messages.text("skill_panel.xp_gain_label"),
            NamedColor::Gold,
        )),
        PanelSegment::Span(StyledSpan::colored(xp_gain, NamedColor::DarkAqua)),
    ]
}

fn primary_level_line(
    messages: &Messages,
    level: u32,
    experience: u32,
    required_experience: Option<u32>,
) -> Vec<PanelSegment> {
    let mut segments = vec![
        PanelSegment::Span(StyledSpan::colored(
            messages.text("skill_panel.level_label"),
            NamedColor::Gold,
        )),
        PanelSegment::Span(StyledSpan::colored(level.to_string(), NamedColor::Yellow)),
        PanelSegment::Span(StyledSpan::plain(" ")),
        PanelSegment::Span(StyledSpan::colored(
            messages.text("skill_panel.xp_label"),
            NamedColor::DarkAqua,
        )),
        PanelSegment::Span(StyledSpan::colored("(", NamedColor::Yellow)),
    ];
    match required_experience {
        Some(required) => {
            segments.push(PanelSegment::Span(StyledSpan::colored(
                experience.to_string(),
                NamedColor::Gold,
            )));
            segments.push(PanelSegment::Span(StyledSpan::colored(
                "/",
                NamedColor::Yellow,
            )));
            segments.push(PanelSegment::Span(StyledSpan::colored(
                required.to_string(),
                NamedColor::Gold,
            )));
        }
        None => {
            segments.push(PanelSegment::Span(StyledSpan::colored(
                messages.text("skill_panel.xp_max"),
                NamedColor::Gold,
            )));
        }
    }
    segments.push(PanelSegment::Span(StyledSpan::colored(
        ")",
        NamedColor::Yellow,
    )));
    segments
}

fn child_level_line(
    messages: &Messages,
    level: u32,
    parents: &[(String, u32)],
) -> Vec<PanelSegment> {
    let mut segments = vec![
        PanelSegment::Span(StyledSpan::colored(
            messages.text("skill_panel.child_level_prefix"),
            NamedColor::DarkAqua,
        )),
        PanelSegment::Span(StyledSpan::colored(level.to_string(), NamedColor::Yellow)),
        PanelSegment::Span(StyledSpan::colored(
            messages.text("skill_panel.child_level_separator"),
            NamedColor::DarkAqua,
        )),
    ];
    for (index, (parent_name, parent_level)) in parents.iter().enumerate() {
        if index > 0 {
            segments.push(PanelSegment::Span(StyledSpan::colored(
                ", ",
                NamedColor::Gray,
            )));
        }
        segments.push(PanelSegment::Span(StyledSpan::colored(
            parent_name.as_str(),
            NamedColor::Green,
        )));
        segments.push(PanelSegment::Span(StyledSpan::colored(
            "(",
            NamedColor::Gold,
        )));
        segments.push(PanelSegment::Span(StyledSpan::colored(
            messages.text("skill_panel.child_parent_level_prefix"),
            NamedColor::DarkAqua,
        )));
        segments.push(PanelSegment::Span(StyledSpan::colored(
            parent_level.to_string(),
            NamedColor::Yellow,
        )));
        segments.push(PanelSegment::Span(StyledSpan::colored(
            ")",
            NamedColor::Gold,
        )));
    }
    segments
}

fn sub_skill_segment(messages: &Messages, entry: &SubSkillEntry) -> PanelSegment {
    match entry {
        SubSkillEntry::Locked { unlock_level } => {
            let locked_name = messages.text("skill_panel.locked_name");
            let tooltip = vec![
                vec![StyledSpan::colored(locked_name, NamedColor::Gray)],
                vec![StyledSpan::colored(
                    messages.text("skill_panel.locked_banner"),
                    NamedColor::DarkGray,
                )],
                Vec::new(),
                vec![StyledSpan::colored(
                    messages.format("skill_panel.level_requirement", &[("level", unlock_level)]),
                    NamedColor::Blue,
                )],
            ];
            PanelSegment::HoverGroup {
                spans: vec![
                    StyledSpan::colored("@", NamedColor::Yellow),
                    StyledSpan::colored(locked_name, NamedColor::Gray),
                ],
                tooltip,
            }
        }
        SubSkillEntry::Unlocked {
            name,
            kind,
            rank,
            is_max_rank,
            next_upgrade_level,
            description,
        } => {
            let name_color = if *is_max_rank {
                NamedColor::Gold
            } else {
                NamedColor::DarkAqua
            };
            let (kind_key, kind_color) = match kind {
                SubSkillKind::Passive => ("skill_panel.type_passive", NamedColor::Green),
                SubSkillKind::Active => ("skill_panel.type_active", NamedColor::DarkRed),
                SubSkillKind::SuperAbility => {
                    ("skill_panel.type_super_ability", NamedColor::LightPurple)
                }
            };
            let mut tooltip = vec![
                vec![StyledSpan::colored(name.as_str(), name_color)],
                vec![StyledSpan::colored(messages.text(kind_key), kind_color).bold()],
            ];
            if let Some(rank) = rank {
                tooltip.push(vec![
                    StyledSpan::colored(
                        messages.text("skill_panel.rank_label"),
                        NamedColor::Yellow,
                    )
                    .bold(),
                    StyledSpan::plain(" "),
                    StyledSpan::colored(rank.to_string(), NamedColor::White),
                ]);
            }
            if let Some(next_level) = next_upgrade_level {
                tooltip.push(vec![
                    StyledSpan::colored(
                        messages.format("skill_panel.next_upgrade", &[("level", next_level)]),
                        NamedColor::Gray,
                    )
                    .italic(),
                ]);
            }
            tooltip.push(vec![StyledSpan::colored(
                messages.text("skill_panel.description_label"),
                NamedColor::DarkPurple,
            )]);
            tooltip.push(vec![StyledSpan::colored(
                description.as_str(),
                NamedColor::White,
            )]);

            PanelSegment::HoverGroup {
                spans: vec![
                    StyledSpan::colored("@", NamedColor::Yellow),
                    StyledSpan::colored(name.as_str(), name_color),
                ],
                tooltip,
            }
        }
    }
}

fn stat_line(stat: &StatEntry) -> Vec<PanelSegment> {
    match stat {
        StatEntry::KeyValue { label, value } => vec![
            PanelSegment::Span(StyledSpan::colored(
                format!("{label}: "),
                NamedColor::DarkAqua,
            )),
            PanelSegment::Span(StyledSpan::colored(value.as_str(), NamedColor::Green)),
        ],
        StatEntry::Custom(text) => vec![PanelSegment::Span(StyledSpan::colored(
            text.as_str(),
            NamedColor::DarkAqua,
        ))],
    }
}

fn skill_sections(
    messages: &Messages,
    skill: SkillType,
    level: u32,
    context: &SkillPanelContext<'_>,
) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    match skill {
        SkillType::Mining => mining_sections(messages, level, context),
        SkillType::Woodcutting => woodcutting_sections(messages, level, context),
        SkillType::Herbalism => herbalism_sections(messages, level, context),
        SkillType::Excavation => excavation_sections(messages, level, context),
        SkillType::Axes => axes_sections(messages, level),
        SkillType::Swords => swords_sections(messages, level, context.swords_config),
        SkillType::Maces => maces_sections(messages, level, context.maces_config),
        SkillType::Spears => spears_sections(messages, level, context.spears_config),
        SkillType::Unarmed => unarmed_sections(messages, level, context.ability_registry),
        SkillType::Acrobatics => acrobatics_sections(messages, level),
        SkillType::Forging => forging_sections(messages, level),
        SkillType::Alchemy => alchemy_sections(messages, level, context.alchemy_config),
        SkillType::Taming => (Vec::new(), Vec::new()),
        SkillType::Archery => (Vec::new(), Vec::new()),
        SkillType::Crossbows => (Vec::new(), Vec::new()),
        SkillType::Tridents => (Vec::new(), Vec::new()),
    }
}

fn mining_sections(
    messages: &Messages,
    level: u32,
    context: &SkillPanelContext<'_>,
) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let sub_skills = vec![
        ability_sub_skill(
            messages,
            AbilityId::SuperBreaker,
            "skill_panel.sub_skill.super_breaker.description",
            context.ability_registry,
            level,
        ),
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.mining_efficiency.name",
            "skill_panel.sub_skill.mining_efficiency.description",
        ),
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.double_drops.name",
            "skill_panel.sub_skill.double_drops.description",
        ),
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.triple_drops.name",
            "skill_panel.sub_skill.triple_drops.description",
        ),
    ];

    let drops = DropProbabilities::for_mining_level(level);
    let efficiency = context.mining_effects.speed_bonus(level);
    let mut stats = vec![
        stat_kv(
            messages,
            "skill_panel.stat.double_drop_chance",
            format_percent(f64::from(drops.double)),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.triple_drop_chance",
            format_percent(f64::from(drops.triple)),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.mining_efficiency",
            format!("+{efficiency:.2}"),
        ),
    ];
    if let Some(length) = ability_length_stat(
        messages,
        AbilityId::SuperBreaker,
        context.ability_registry,
        level,
    ) {
        stats.push(length);
    }
    (sub_skills, stats)
}

fn woodcutting_sections(
    messages: &Messages,
    level: u32,
    context: &SkillPanelContext<'_>,
) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let sub_skills = vec![ability_sub_skill(
        messages,
        AbilityId::TreeFeller,
        "skill_panel.sub_skill.tree_feller.description",
        context.ability_registry,
        level,
    )];
    let stats = ability_length_stat(
        messages,
        AbilityId::TreeFeller,
        context.ability_registry,
        level,
    )
    .into_iter()
    .collect();
    (sub_skills, stats)
}

fn herbalism_sections(
    messages: &Messages,
    level: u32,
    context: &SkillPanelContext<'_>,
) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let config = context.herbalism_config;
    let shroom_thumb = if level < config.shroom_thumb.unlock_level {
        SubSkillEntry::Locked {
            unlock_level: config.shroom_thumb.unlock_level,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.shroom_thumb.name",
            "skill_panel.sub_skill.shroom_thumb.description",
        )
    };
    let hylian_luck = if level < config.hylian_luck.unlock_level {
        SubSkillEntry::Locked {
            unlock_level: config.hylian_luck.unlock_level,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.hylian_luck.name",
            "skill_panel.sub_skill.hylian_luck.description",
        )
    };
    let sub_skills = vec![
        ability_sub_skill(
            messages,
            AbilityId::GreenTerra,
            "skill_panel.sub_skill.green_terra.description",
            context.ability_registry,
            level,
        ),
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.herbalism_double_drops.name",
            "skill_panel.sub_skill.herbalism_double_drops.description",
        ),
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.green_thumb.name",
            "skill_panel.sub_skill.green_thumb.description",
        ),
        shroom_thumb,
        hylian_luck,
    ];

    let mut stats = vec![
        stat_kv(
            messages,
            "skill_panel.stat.double_drop_chance",
            format_percent(
                herbalism::double_drops::double_chance(&config.double_drops, level) * PERCENT_SCALE,
            ),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.green_thumb_crop_chance",
            format_percent(
                herbalism::green_thumb::crop_chance(&config.green_thumb, level) * PERCENT_SCALE,
            ),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.green_thumb_block_chance",
            format_percent(
                herbalism::green_thumb::block_chance(&config.green_thumb, level, false)
                    * PERCENT_SCALE,
            ),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.shroom_thumb_chance",
            format_percent(
                herbalism::shroom_thumb::chance(&config.shroom_thumb, level) * PERCENT_SCALE,
            ),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.hylian_luck_chance",
            format_percent(
                herbalism::hylian_luck::chance(&config.hylian_luck, level) * PERCENT_SCALE,
            ),
        ),
    ];
    if let Some(length) = ability_length_stat(
        messages,
        AbilityId::GreenTerra,
        context.ability_registry,
        level,
    ) {
        stats.push(length);
    }
    (sub_skills, stats)
}

fn excavation_sections(
    messages: &Messages,
    level: u32,
    context: &SkillPanelContext<'_>,
) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let config = context.excavation_config;
    let archaeology = match config.min_unlock_level() {
        Some(unlock_level) if level < unlock_level => SubSkillEntry::Locked { unlock_level },
        _ => passive_sub_skill(
            messages,
            "skill_panel.sub_skill.archaeology.name",
            "skill_panel.sub_skill.archaeology.description",
        ),
    };
    let sub_skills = vec![
        ability_sub_skill(
            messages,
            AbilityId::GigaDrillBreaker,
            "skill_panel.sub_skill.giga_drill_breaker.description",
            context.ability_registry,
            level,
        ),
        archaeology,
    ];

    let (unlocked, total, next_unlock) = config.unlocked_summary(level);
    let treasures_value = match next_unlock {
        Some(next_level) => messages.format(
            "skill_panel.stat.excavation_treasures_next_value",
            &[
                ("unlocked", &unlocked),
                ("total", &total),
                ("level", &next_level),
            ],
        ),
        None => messages.format(
            "skill_panel.stat.excavation_treasures_value",
            &[("unlocked", &unlocked), ("total", &total)],
        ),
    };
    let mut stats = vec![stat_kv(
        messages,
        "skill_panel.stat.excavation_treasures",
        treasures_value,
    )];
    if let Some(length) = ability_length_stat(
        messages,
        AbilityId::GigaDrillBreaker,
        context.ability_registry,
        level,
    ) {
        stats.push(length);
        stats.push(stat_kv(
            messages,
            "skill_panel.stat.giga_drill_breaker_bonuses",
            messages.format(
                "skill_panel.stat.giga_drill_breaker_bonuses_value",
                &[
                    (
                        "treasure",
                        &format!(
                            "{:.1}",
                            config.giga_drill_breaker.treasure_chance_multiplier
                        ),
                    ),
                    (
                        "xp",
                        &format!("{:.1}", config.giga_drill_breaker.xp_multiplier),
                    ),
                ],
            ),
        ));
    }
    (sub_skills, stats)
}

fn axes_sections(messages: &Messages, level: u32) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let sub_skills = vec![
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.critical_hits.name",
            "skill_panel.sub_skill.critical_hits.description",
        ),
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.armor_impact.name",
            "skill_panel.sub_skill.armor_impact.description",
        ),
    ];
    let stats = vec![
        stat_kv(
            messages,
            "skill_panel.stat.critical_hit_chance",
            format_percent(axes::effects::critical_chance(level) * PERCENT_SCALE),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.critical_hit_multiplier",
            messages.format(
                "skill_panel.stat.critical_hit_multiplier_value",
                &[
                    (
                        "pvp",
                        &format!("{:.1}", axes::effects::PVP_CRITICAL_MULTIPLIER),
                    ),
                    (
                        "pve",
                        &format!("{:.1}", axes::effects::PVE_CRITICAL_MULTIPLIER),
                    ),
                ],
            ),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.armor_impact_chance",
            format_percent(limit_break::chance(&axes::ARMOR_IMPACT, level) * PERCENT_SCALE),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.armor_impact_durability",
            messages.format(
                "skill_panel.stat.armor_impact_durability_value",
                &[(
                    "durability",
                    &limit_break::durability_loss(&axes::ARMOR_IMPACT, level),
                )],
            ),
        ),
    ];
    (sub_skills, stats)
}

fn swords_sections(
    messages: &Messages,
    level: u32,
    config: &SwordsConfig,
) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let bonus_damage_sub_skill = if level < swords::effects::BONUS_LEVEL {
        SubSkillEntry::Locked {
            unlock_level: swords::effects::BONUS_LEVEL,
        }
    } else {
        let is_max_rank = level >= swords::effects::HIGH_BONUS_LEVEL;
        SubSkillEntry::Unlocked {
            name: messages
                .text("skill_panel.sub_skill.swords_bonus_damage.name")
                .to_owned(),
            kind: SubSkillKind::Passive,
            rank: Some(if is_max_rank { 2 } else { 1 }),
            is_max_rank,
            next_upgrade_level: (!is_max_rank).then_some(swords::effects::HIGH_BONUS_LEVEL),
            description: messages
                .text("skill_panel.sub_skill.swords_bonus_damage.description")
                .to_owned(),
        }
    };
    let sub_skills = vec![
        bonus_damage_sub_skill,
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.counter_attack.name",
            "skill_panel.sub_skill.counter_attack.description",
        ),
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.rupture.name",
            "skill_panel.sub_skill.rupture.description",
        ),
    ];

    let total_rupture_damage = swords::rupture_manager::damage_per_tick(&config.rupture, level)
        * config.rupture.duration_ticks as f32;
    let rupture_duration = format_ticks_as_seconds(config.rupture.duration_ticks);
    let stats = vec![
        stat_kv(
            messages,
            "skill_panel.stat.swords_bonus_damage",
            format!("+{:.1}", swords::effects::bonus_damage(level)),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.counter_attack_chance",
            format_percent(swords::counter::chance(&config.counter, level) * PERCENT_SCALE),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.counter_reflect_chance",
            format_percent(config.counter.reflect_chance * PERCENT_SCALE),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.rupture_chance",
            format_percent(swords::rupture_manager::chance(&config.rupture, level) * PERCENT_SCALE),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.rupture_effect",
            messages.format(
                "skill_panel.stat.rupture_effect_value",
                &[
                    ("damage", &format!("{total_rupture_damage:.1}")),
                    ("duration", &rupture_duration),
                ],
            ),
        ),
    ];
    (sub_skills, stats)
}

fn maces_sections(
    messages: &Messages,
    level: u32,
    config: &MacesConfig,
) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let cripple_sub_skill = if level < config.cripple.unlock_level {
        SubSkillEntry::Locked {
            unlock_level: config.cripple.unlock_level,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.cripple.name",
            "skill_panel.sub_skill.cripple.description",
        )
    };
    let crush_sub_skill = if level < config.crush.unlock_level {
        SubSkillEntry::Locked {
            unlock_level: config.crush.unlock_level,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.crush.name",
            "skill_panel.sub_skill.crush.description",
        )
    };
    let sub_skills = vec![cripple_sub_skill, crush_sub_skill];

    let pvp_level = format_effect_level(config.cripple.pvp_amplifier);
    let pve_level = format_effect_level(config.cripple.pve_amplifier);
    let pvp_duration = format_ticks_as_seconds(config.cripple.pvp_duration_ticks);
    let pve_duration = format_ticks_as_seconds(config.cripple.pve_duration_ticks);
    let pvp_bonus = format!(
        "{:.2}",
        maces::crush::bonus_damage(&config.crush, level, true)
    );
    let pve_bonus = format!(
        "{:.2}",
        maces::crush::bonus_damage(&config.crush, level, false)
    );
    let stats = vec![
        stat_kv(
            messages,
            "skill_panel.stat.cripple_chance",
            format_percent(maces::cripple::base_chance(&config.cripple, level) * PERCENT_SCALE),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.cripple_effect",
            messages.format(
                "skill_panel.stat.cripple_effect_value",
                &[
                    ("pvp_level", &pvp_level),
                    ("pvp_duration", &pvp_duration),
                    ("pve_level", &pve_level),
                    ("pve_duration", &pve_duration),
                ],
            ),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.crush_bonus_damage",
            messages.format(
                "skill_panel.stat.crush_bonus_damage_value",
                &[("pvp", &pvp_bonus), ("pve", &pve_bonus)],
            ),
        ),
    ];
    (sub_skills, stats)
}

fn spears_sections(
    messages: &Messages,
    level: u32,
    config: &SpearsConfig,
) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let mastery_sub_skill = if level < config.spear_mastery.unlock_level {
        SubSkillEntry::Locked {
            unlock_level: config.spear_mastery.unlock_level,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.spear_mastery.name",
            "skill_panel.sub_skill.spear_mastery.description",
        )
    };
    let momentum_sub_skill = if level < config.momentum.unlock_level {
        SubSkillEntry::Locked {
            unlock_level: config.momentum.unlock_level,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.momentum.name",
            "skill_panel.sub_skill.momentum.description",
        )
    };
    let sub_skills = vec![mastery_sub_skill, momentum_sub_skill];

    let pvp_bonus = format!(
        "{:.2}",
        spears::mastery::bonus_damage(
            &config.spear_mastery,
            level,
            true,
            spears::FULL_ATTACK_STRENGTH,
        )
    );
    let pve_bonus = format!(
        "{:.2}",
        spears::mastery::bonus_damage(
            &config.spear_mastery,
            level,
            false,
            spears::FULL_ATTACK_STRENGTH,
        )
    );
    let speed_level = format_effect_level(config.momentum.amplifier);
    let duration =
        format_ticks_as_seconds(spears::momentum::duration_ticks(&config.momentum, level));
    let stats = vec![
        stat_kv(
            messages,
            "skill_panel.stat.spear_mastery_bonus_damage",
            messages.format(
                "skill_panel.stat.spear_mastery_bonus_damage_value",
                &[("pvp", &pvp_bonus), ("pve", &pve_bonus)],
            ),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.momentum_chance",
            format_percent(spears::momentum::base_chance(&config.momentum, level) * PERCENT_SCALE),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.momentum_effect",
            messages.format(
                "skill_panel.stat.momentum_effect_value",
                &[("level", &speed_level), ("duration", &duration)],
            ),
        ),
    ];
    (sub_skills, stats)
}

fn unarmed_sections(
    messages: &Messages,
    level: u32,
    registry: &AbilityRegistry,
) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let disarm_sub_skill = if level < unarmed::disarm::MIN_LEVEL {
        SubSkillEntry::Locked {
            unlock_level: unarmed::disarm::MIN_LEVEL,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.disarm.name",
            "skill_panel.sub_skill.disarm.description",
        )
    };
    let sub_skills = vec![
        ability_sub_skill(
            messages,
            AbilityId::Berserk,
            "skill_panel.sub_skill.berserk.description",
            registry,
            level,
        ),
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.unarmed_bonus_damage.name",
            "skill_panel.sub_skill.unarmed_bonus_damage.description",
        ),
        disarm_sub_skill,
    ];

    let mut stats = vec![
        stat_kv(
            messages,
            "skill_panel.stat.unarmed_bonus_damage",
            format!("+{:.1}", unarmed::effects::bonus_damage(level)),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.disarm_chance",
            format_percent(unarmed::disarm::disarm_chance(level) * PERCENT_SCALE),
        ),
    ];
    if let Some(length) = ability_length_stat(messages, AbilityId::Berserk, registry, level) {
        stats.push(length);
    }
    (sub_skills, stats)
}

fn acrobatics_sections(messages: &Messages, level: u32) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let sub_skills = vec![
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.roll.name",
            "skill_panel.sub_skill.roll.description",
        ),
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.dodge.name",
            "skill_panel.sub_skill.dodge.description",
        ),
    ];
    let roll_chance = format!("{:.2}", acrobatics::roll_chance(level) * PERCENT_SCALE);
    let roll_damage = format!("{:.0}", acrobatics::ROLL_DAMAGE_REDUCTION);
    let stats = vec![
        stat_kv(
            messages,
            "skill_panel.stat.roll_reduction",
            messages.format(
                "skill_panel.stat.roll_reduction_value",
                &[("chance", &roll_chance), ("damage", &roll_damage)],
            ),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.dodge_chance",
            format_percent(acrobatics::dodge_chance(level) * PERCENT_SCALE),
        ),
    ];
    (sub_skills, stats)
}

fn forging_sections(messages: &Messages, level: u32) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let has_double_repair = level >= repair::DOUBLE_REPAIR_MIN_LEVEL;
    let repair_mastery = SubSkillEntry::Unlocked {
        name: messages
            .text("skill_panel.sub_skill.repair_mastery.name")
            .to_owned(),
        kind: SubSkillKind::Passive,
        rank: Some(if has_double_repair { 2 } else { 1 }),
        is_max_rank: has_double_repair,
        next_upgrade_level: (!has_double_repair).then_some(repair::DOUBLE_REPAIR_MIN_LEVEL),
        description: messages
            .text("skill_panel.sub_skill.repair_mastery.description")
            .to_owned(),
    };
    let arcane_forging = if level < repair::ENCHANT_UPGRADE_MIN_LEVEL {
        SubSkillEntry::Locked {
            unlock_level: repair::ENCHANT_UPGRADE_MIN_LEVEL,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.arcane_forging.name",
            "skill_panel.sub_skill.arcane_forging.description",
        )
    };
    let sub_skills = vec![repair_mastery, arcane_forging];

    let stats = vec![
        stat_kv(
            messages,
            "skill_panel.stat.repair_bonus",
            format!("+{:.2}%", repair::repair_bonus(level) * PERCENT_SCALE),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.double_repair_chance",
            format_percent(repair::double_repair_chance(level) * PERCENT_SCALE),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.enchant_upgrade_chance",
            format_percent(repair::enchant_upgrade_chance(level) * PERCENT_SCALE),
        ),
    ];
    (sub_skills, stats)
}

fn alchemy_sections(
    messages: &Messages,
    level: u32,
    config: &AlchemyConfig,
) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let catalysis_sub_skill = if level < config.catalysis.unlock_level {
        SubSkillEntry::Locked {
            unlock_level: config.catalysis.unlock_level,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.catalysis.name",
            "skill_panel.sub_skill.catalysis.description",
        )
    };
    let speed = alchemy::catalysis::speed_multiplier(&config.catalysis, level);
    let stats = vec![stat_kv(
        messages,
        "skill_panel.stat.catalysis_speed",
        format!("{speed:.2}x"),
    )];
    (vec![catalysis_sub_skill], stats)
}

fn child_skill_sections(
    messages: &Messages,
    child: ChildSkillType,
    level: u32,
    context: &SkillPanelContext<'_>,
) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    match child {
        ChildSkillType::Salvage => salvage_sections(messages, level, context.salvage_config),
        ChildSkillType::Smelting => smelting_sections(messages, level, context.smelting_config),
    }
}

fn smelting_sections(
    messages: &Messages,
    level: u32,
    config: &SmeltingConfig,
) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let understanding_the_art = if level < config.understanding_the_art.unlock_level {
        SubSkillEntry::Locked {
            unlock_level: config.understanding_the_art.unlock_level,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.understanding_the_art.name",
            "skill_panel.sub_skill.understanding_the_art.description",
        )
    };
    let fuel_efficiency = if level < config.fuel_efficiency.unlock_level {
        SubSkillEntry::Locked {
            unlock_level: config.fuel_efficiency.unlock_level,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.fuel_efficiency.name",
            "skill_panel.sub_skill.fuel_efficiency.description",
        )
    };
    let second_smelt = if level < config.second_smelt.unlock_level {
        SubSkillEntry::Locked {
            unlock_level: config.second_smelt.unlock_level,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.second_smelt.name",
            "skill_panel.sub_skill.second_smelt.description",
        )
    };
    let sub_skills = vec![understanding_the_art, fuel_efficiency, second_smelt];

    let xp_multiplier =
        smelting::understanding_the_art::exp_multiplier(&config.understanding_the_art, level);
    let burn_multiplier =
        smelting::fuel_efficiency::burn_time_multiplier(&config.fuel_efficiency, level);
    let second_smelt_chance =
        smelting::second_smelt::chance(&config.second_smelt, level) * PERCENT_SCALE;
    let stats = vec![
        stat_kv(
            messages,
            "skill_panel.stat.smelting_xp_multiplier",
            format!("{xp_multiplier:.2}x"),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.fuel_efficiency_multiplier",
            format!("{burn_multiplier:.2}x"),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.second_smelt_chance",
            format_percent(second_smelt_chance),
        ),
    ];
    (sub_skills, stats)
}

fn salvage_sections(
    messages: &Messages,
    level: u32,
    config: &SalvageConfig,
) -> (Vec<SubSkillEntry>, Vec<StatEntry>) {
    let scrap_collector = passive_sub_skill(
        messages,
        "skill_panel.sub_skill.scrap_collector.name",
        "skill_panel.sub_skill.scrap_collector.description",
    );
    let advanced_salvage = if level < config.advanced_salvage.unlock_level {
        SubSkillEntry::Locked {
            unlock_level: config.advanced_salvage.unlock_level,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.advanced_salvage.name",
            "skill_panel.sub_skill.advanced_salvage.description",
        )
    };
    let arcane_salvage = if level < config.arcane_salvage.unlock_level {
        SubSkillEntry::Locked {
            unlock_level: config.arcane_salvage.unlock_level,
        }
    } else {
        passive_sub_skill(
            messages,
            "skill_panel.sub_skill.arcane_salvage.name",
            "skill_panel.sub_skill.arcane_salvage.description",
        )
    };
    let sub_skills = vec![scrap_collector, advanced_salvage, arcane_salvage];

    let max_yield =
        salvage::calculator::yield_ratio(&config.scrap_collector, level) * PERCENT_SCALE;
    let damaged_status = if level >= config.advanced_salvage.unlock_level {
        messages
            .text("skill_panel.stat.salvage_damaged_unlocked")
            .to_owned()
    } else {
        messages.format(
            "skill_panel.stat.salvage_damaged_locked",
            &[("level", &config.advanced_salvage.unlock_level)],
        )
    };
    let full_chance =
        salvage::arcane::full_extract_chance(&config.arcane_salvage, level) * PERCENT_SCALE;
    let partial_chance =
        salvage::arcane::partial_extract_chance(&config.arcane_salvage, level) * PERCENT_SCALE;
    let stats = vec![
        stat_kv(
            messages,
            "skill_panel.stat.salvage_max_yield",
            format_percent(max_yield),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.salvage_damaged_items",
            damaged_status,
        ),
        stat_kv(
            messages,
            "skill_panel.stat.arcane_salvage_full",
            format_percent(full_chance),
        ),
        stat_kv(
            messages,
            "skill_panel.stat.arcane_salvage_partial",
            format_percent(partial_chance),
        ),
    ];
    (sub_skills, stats)
}

fn passive_sub_skill(messages: &Messages, name_key: &str, description_key: &str) -> SubSkillEntry {
    SubSkillEntry::Unlocked {
        name: messages.text(name_key).to_owned(),
        kind: SubSkillKind::Passive,
        rank: None,
        is_max_rank: false,
        next_upgrade_level: None,
        description: messages.text(description_key).to_owned(),
    }
}

fn ability_sub_skill(
    messages: &Messages,
    ability_id: AbilityId,
    description_key: &str,
    registry: &AbilityRegistry,
    level: u32,
) -> SubSkillEntry {
    let definition = registry.get(ability_id);
    if let Some(definition) = definition
        && !definition.is_unlocked(level)
    {
        return SubSkillEntry::Locked {
            unlock_level: definition.unlock_level,
        };
    }
    let name = messages.text(ability_id.name_key()).to_owned();
    let description = messages.text(description_key).to_owned();
    let unlock_level = definition.map_or(1, |def| def.unlock_level);
    let toggle_level = definition.and_then(AbilityDefinition::toggle_level);
    let (rank, is_max_rank, next_upgrade_level) = match toggle_level {
        Some(threshold) if threshold <= unlock_level => (Some(1), true, None),
        Some(threshold) if level >= threshold => (Some(2), true, None),
        Some(threshold) => (Some(1), false, Some(threshold)),
        None => (None, false, None),
    };
    SubSkillEntry::Unlocked {
        name,
        kind: SubSkillKind::SuperAbility,
        rank,
        is_max_rank,
        next_upgrade_level,
        description,
    }
}

fn ability_length_stat(
    messages: &Messages,
    ability_id: AbilityId,
    registry: &AbilityRegistry,
    level: u32,
) -> Option<StatEntry> {
    let definition = registry.get(ability_id)?;
    if !definition.is_unlocked(level) {
        return None;
    }
    let ability_name = messages.text(ability_id.name_key());
    let label = messages.format(
        "skill_panel.stat.ability_length",
        &[("ability", &ability_name)],
    );
    let value = if definition.is_toggle_mode(level) {
        messages.text("skill_panel.ability_toggle").to_owned()
    } else {
        let seconds = definition.duration_at_level(level).as_secs_f64().round() as u64;
        format!("{seconds}s")
    };
    Some(StatEntry::KeyValue { label, value })
}

fn stat_kv(messages: &Messages, label_key: &str, value: String) -> StatEntry {
    StatEntry::KeyValue {
        label: messages.text(label_key).to_owned(),
        value,
    }
}

fn format_percent(percent: f64) -> String {
    format!("{percent:.2}%")
}

fn format_ticks_as_seconds(ticks: u32) -> String {
    if ticks.is_multiple_of(TICKS_PER_SECOND) {
        format!("{}s", ticks / TICKS_PER_SECOND)
    } else {
        format!("{:.1}s", f64::from(ticks) / f64::from(TICKS_PER_SECOND))
    }
}

fn format_effect_level(amplifier: u8) -> String {
    match amplifier {
        0 => "I".to_owned(),
        1 => "II".to_owned(),
        2 => "III".to_owned(),
        3 => "IV".to_owned(),
        4 => "V".to_owned(),
        _ => (u16::from(amplifier) + 1).to_string(),
    }
}

const fn xp_gain_key(skill: SkillType) -> &'static str {
    match skill {
        SkillType::Mining => "skill_panel.xp_gain.mining",
        SkillType::Woodcutting => "skill_panel.xp_gain.woodcutting",
        SkillType::Herbalism => "skill_panel.xp_gain.herbalism",
        SkillType::Excavation => "skill_panel.xp_gain.excavation",
        SkillType::Axes => "skill_panel.xp_gain.axes",
        SkillType::Swords => "skill_panel.xp_gain.swords",
        SkillType::Maces => "skill_panel.xp_gain.maces",
        SkillType::Spears => "skill_panel.xp_gain.spears",
        SkillType::Unarmed => "skill_panel.xp_gain.unarmed",
        SkillType::Acrobatics => "skill_panel.xp_gain.acrobatics",
        SkillType::Forging => "skill_panel.xp_gain.forging",
        SkillType::Alchemy => "skill_panel.xp_gain.alchemy",
        SkillType::Taming => "skill_panel.xp_gain.taming",
        SkillType::Archery => "skill_panel.xp_gain.archery",
        SkillType::Crossbows => "skill_panel.xp_gain.crossbows",
        SkillType::Tridents => "skill_panel.xp_gain.tridents",
    }
}

fn render_line(segments: &[PanelSegment]) -> TextComponent {
    if segments.is_empty() {
        return TextComponent::text("");
    }
    let mut root = TextComponent::text("");
    for segment in segments {
        match segment {
            PanelSegment::Span(span) => {
                root = root.add_child(render_span(span));
            }
            PanelSegment::HoverGroup { spans, tooltip } => {
                let mut group = TextComponent::text("");
                for span in spans {
                    group = group.add_child(render_span(span));
                }
                group = group.hover_show_text(render_tooltip(tooltip));
                root = root.add_child(group);
            }
        }
    }
    root
}

fn render_span(span: &StyledSpan) -> TextComponent {
    let mut component = TextComponent::text(&span.text);
    if let Some(color) = span.color {
        component = component.color_named(color);
    }
    if span.bold {
        component = component.bold(true);
    }
    if span.italic {
        component = component.italic(true);
    }
    component
}

fn render_tooltip(lines: &[Vec<StyledSpan>]) -> TextComponent {
    let mut tooltip = TextComponent::text("");
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            tooltip = tooltip.add_child(TextComponent::text("\n"));
        }
        for span in line {
            tooltip = tooltip.add_child(render_span(span));
        }
    }
    tooltip
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    struct TestPanelConfigs {
        mining_effects: MiningEffects,
        herbalism_config: HerbalismConfig,
        excavation_config: ExcavationConfig,
        swords_config: SwordsConfig,
        maces_config: MacesConfig,
        spears_config: SpearsConfig,
        alchemy_config: AlchemyConfig,
        salvage_config: SalvageConfig,
        smelting_config: SmeltingConfig,
        ability_registry: AbilityRegistry,
    }

    impl TestPanelConfigs {
        fn as_context(&self) -> SkillPanelContext<'_> {
            SkillPanelContext {
                mining_effects: &self.mining_effects,
                herbalism_config: &self.herbalism_config,
                excavation_config: &self.excavation_config,
                swords_config: &self.swords_config,
                maces_config: &self.maces_config,
                spears_config: &self.spears_config,
                alchemy_config: &self.alchemy_config,
                salvage_config: &self.salvage_config,
                smelting_config: &self.smelting_config,
                ability_registry: &self.ability_registry,
            }
        }
    }

    fn test_configs() -> TestPanelConfigs {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let directory = std::env::temp_dir().join(format!(
            "rummo-panel-{}-{}",
            std::process::id(),
            timestamp.as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let mining_effects = MiningEffects::load(&directory.join("mining.toml")).unwrap();
        let herbalism_config = HerbalismConfig::load(&directory.join("herbalism.toml")).unwrap();
        let excavation_config =
            ExcavationConfig::load(&directory.join("excavation_treasures.toml")).unwrap();
        let swords_config = SwordsConfig::load(&directory.join("swords.toml")).unwrap();
        let maces_config = MacesConfig::load(&directory.join("maces.toml")).unwrap();
        let spears_config = SpearsConfig::load(&directory.join("spears.toml")).unwrap();
        let alchemy_config = AlchemyConfig::load(&directory.join("alchemy.toml")).unwrap();
        let salvage_config = SalvageConfig::load(&directory.join("salvage.toml")).unwrap();
        let smelting_config = SmeltingConfig::load(&directory.join("smelting.toml")).unwrap();
        let ability_registry = AbilityRegistry::load(&directory.join("abilities.toml")).unwrap();
        fs::remove_dir_all(&directory).unwrap();
        TestPanelConfigs {
            mining_effects,
            herbalism_config,
            excavation_config,
            swords_config,
            maces_config,
            spears_config,
            alchemy_config,
            salvage_config,
            smelting_config,
            ability_registry,
        }
    }

    fn skill_info(
        skill: SkillType,
        level: u32,
        experience: u32,
        required_experience: Option<u32>,
    ) -> SkillInfo {
        SkillInfo {
            player_uuid: 1,
            skill_id: skill.id(),
            level,
            experience,
            required_experience,
        }
    }

    fn plain_lines(panel: &SkillPanel) -> Vec<String> {
        panel
            .lines
            .iter()
            .map(|line| {
                let mut text = String::new();
                for segment in line {
                    match segment {
                        PanelSegment::Span(span) => text.push_str(&span.text),
                        PanelSegment::HoverGroup { spans, .. } => {
                            for span in spans {
                                text.push_str(&span.text);
                            }
                        }
                    }
                }
                text
            })
            .collect()
    }

    fn hover_groups(panel: &SkillPanel) -> Vec<(&[StyledSpan], &[Vec<StyledSpan>])> {
        panel
            .lines
            .iter()
            .flat_map(|line| line.iter())
            .filter_map(|segment| match segment {
                PanelSegment::HoverGroup { spans, tooltip } => {
                    Some((spans.as_slice(), tooltip.as_slice()))
                }
                PanelSegment::Span(_) => None,
            })
            .collect()
    }

    fn tooltip_plain_lines(tooltip: &[Vec<StyledSpan>]) -> Vec<String> {
        tooltip
            .iter()
            .map(|line| line.iter().map(|span| span.text.as_str()).collect())
            .collect()
    }

    #[test]
    fn renders_mining_panel_in_english_and_chinese_with_row_wrapping() {
        let configs = test_configs();
        let context = configs.as_context();
        let info = skill_info(SkillType::Mining, 15, 320, Some(1320));

        let en = build_skill_panel(
            &Messages::bundled("en_us"),
            SkillType::Mining,
            info,
            &context,
        );
        assert_eq!(
            plain_lines(&en),
            vec![
                "",
                "",
                "[]=====[] Mining []=====[]",
                "XP GAIN: Mining Stone & Ore",
                "LVL: 15 XP(320/1320)",
                "[]=====[] Sub-Skills []=====[]",
                "@Super Breaker @Mining Efficiency @Double Drops",
                "@Triple Drops",
                "[]=====[] Stats []=====[]",
                "Double Drop Chance: 45.00%",
                "Triple Drop Chance: 15.00%",
                "Mining Efficiency: +1.50",
                "Super Breaker Length: 20s",
            ]
        );

        let groups = hover_groups(&en);
        assert_eq!(groups.len(), 4);
        assert_eq!(groups[0].0[0], StyledSpan::colored("@", NamedColor::Yellow));
        assert_eq!(
            groups[0].0[1],
            StyledSpan::colored("Super Breaker", NamedColor::DarkAqua)
        );
        assert_eq!(
            tooltip_plain_lines(groups[0].1),
            vec![
                "Super Breaker",
                "Super Ability",
                "Rank: 1",
                "Next upgrade at level 54",
                "Description:",
                "Greatly boosts mining efficiency when right-clicking air with a pickaxe.",
            ]
        );
        assert!(groups[0].1[1][0].bold);
        assert_eq!(groups[0].1[1][0].color, Some(NamedColor::LightPurple));
        assert!(groups[0].1[3][0].italic);

        let zh = build_skill_panel(
            &Messages::bundled("zh_cn"),
            SkillType::Mining,
            info,
            &context,
        );
        assert_eq!(
            plain_lines(&zh),
            vec![
                "",
                "",
                "[]=====[] 挖矿 []=====[]",
                "经验来源: 挖掘石头和矿物",
                "等级: 15 XP (320/1320)",
                "[]=====[] 子技能 []=====[]",
                "@超级挖掘机 @挖掘效率 @双倍掉落",
                "@三倍掉落",
                "[]=====[] 统计 []=====[]",
                "双倍掉落概率: 45.00%",
                "三倍掉落概率: 15.00%",
                "挖掘效率加成: +1.50",
                "超级挖掘机持续时间: 20s",
            ]
        );
    }

    #[test]
    fn highlights_super_abilities_gold_and_toggle_mode_at_threshold() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        let mining_toggle = build_skill_panel(
            &en,
            SkillType::Mining,
            skill_info(SkillType::Mining, 54, 0, Some(2000)),
            &context,
        );
        assert!(plain_lines(&mining_toggle).contains(&"Super Breaker Length: Toggle".to_owned()));
        let sb_group = hover_groups(&mining_toggle)[0];
        assert_eq!(
            sb_group.0[1],
            StyledSpan::colored("Super Breaker", NamedColor::Gold)
        );
        assert_eq!(
            tooltip_plain_lines(sb_group.1),
            vec![
                "Super Breaker",
                "Super Ability",
                "Rank: 2",
                "Description:",
                "Greatly boosts mining efficiency when right-clicking air with a pickaxe.",
            ]
        );

        let woodcutting_locked = build_skill_panel(
            &zh,
            SkillType::Woodcutting,
            skill_info(SkillType::Woodcutting, 9, 0, Some(2000)),
            &context,
        );
        assert!(plain_lines(&woodcutting_locked).contains(&"@???".to_owned()));
        assert!(
            !plain_lines(&woodcutting_locked)
                .iter()
                .any(|line| line.contains("伐木者"))
        );
        assert!(
            !plain_lines(&woodcutting_locked)
                .iter()
                .any(|line| line.contains("统计"))
        );

        let woodcutting_toggle = build_skill_panel(
            &zh,
            SkillType::Woodcutting,
            skill_info(SkillType::Woodcutting, 47, 0, Some(2000)),
            &context,
        );
        assert!(plain_lines(&woodcutting_toggle).contains(&"伐木者持续时间: 切换模式".to_owned()));
    }

    #[test]
    fn renders_locked_multi_rank_and_max_level_states_for_swords() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        // Level 74: Bonus Damage is locked.
        let lv74 = build_skill_panel(
            &en,
            SkillType::Swords,
            skill_info(SkillType::Swords, 74, 100, Some(3000)),
            &context,
        );
        assert!(plain_lines(&lv74).contains(&"@??? @Counter Attack @Rupture".to_owned()));
        let locked_group = hover_groups(&lv74)[0];
        assert_eq!(
            locked_group.0[1],
            StyledSpan::colored("???", NamedColor::Gray)
        );
        assert_eq!(
            tooltip_plain_lines(locked_group.1),
            vec!["???", "-=[LOCKED]=-", "", "Level Requirement: 75"]
        );
        assert_eq!(locked_group.1[1][0].color, Some(NamedColor::DarkGray));
        assert_eq!(locked_group.1[3][0].color, Some(NamedColor::Blue));

        // Level 75: Bonus Damage is Rank 1 (DarkAqua, next upgrade at 100).
        let lv75 = build_skill_panel(
            &en,
            SkillType::Swords,
            skill_info(SkillType::Swords, 75, 0, Some(3000)),
            &context,
        );
        let rank1_group = hover_groups(&lv75)[0];
        assert_eq!(
            rank1_group.0[1],
            StyledSpan::colored("Bonus Damage", NamedColor::DarkAqua)
        );
        assert_eq!(
            tooltip_plain_lines(rank1_group.1),
            vec![
                "Bonus Damage",
                "Passive",
                "Rank: 1",
                "Next upgrade at level 100",
                "Description:",
                "Adds flat bonus melee damage when attacking with a sword.",
            ]
        );
        assert!(plain_lines(&lv75).contains(&"Bonus Damage: +2.5".to_owned()));

        // Level 100 (max level): Bonus Damage is Rank 2 (Gold) and XP shows MAX / 满级.
        let lv100_en = build_skill_panel(
            &en,
            SkillType::Swords,
            skill_info(SkillType::Swords, 100, 999, None),
            &context,
        );
        assert!(plain_lines(&lv100_en).contains(&"LVL: 100 XP(MAX)".to_owned()));
        assert!(plain_lines(&lv100_en).contains(&"Bonus Damage: +4.0".to_owned()));
        assert!(plain_lines(&lv100_en).contains(&"Counter Attack Chance: 30.00%".to_owned()));
        assert!(plain_lines(&lv100_en).contains(&"Counter Reflect Chance: 50.00%".to_owned()));
        assert!(plain_lines(&lv100_en).contains(&"Rupture Chance: 66.00%".to_owned()));
        assert!(plain_lines(&lv100_en).contains(&"Rupture Effect: 18.0 DMG / 3s".to_owned()));
        let rank2_group = hover_groups(&lv100_en)[0];
        assert_eq!(
            rank2_group.0[1],
            StyledSpan::colored("Bonus Damage", NamedColor::Gold)
        );

        let lv100_zh = build_skill_panel(
            &zh,
            SkillType::Swords,
            skill_info(SkillType::Swords, 100, 999, None),
            &context,
        );
        assert!(plain_lines(&lv100_zh).contains(&"等级: 100 XP (满级)".to_owned()));
    }

    #[test]
    fn omits_empty_sections_when_no_sub_skills_or_stats_exist() {
        let en = Messages::bundled("en_us");
        let panel = assemble_panel(
            &en,
            "Custom",
            &SkillHeaderProgress::Primary {
                xp_gain: "Testing".to_owned(),
                level: 1,
                experience: 0,
                required_experience: Some(1040),
            },
            &[],
            &[],
        );
        assert_eq!(
            plain_lines(&panel),
            vec![
                String::new(),
                String::new(),
                "[]=====[] Custom []=====[]".to_owned(),
                "XP GAIN: Testing".to_owned(),
                "LVL: 1 XP(0/1040)".to_owned(),
            ]
        );
    }

    #[test]
    fn renders_herbalism_panel_and_stats_in_english_and_chinese() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        // Level 1: Green Terra (unlock 10), Shroom Thumb (unlock 15), and Hylian Luck (unlock 10) are locked.
        let lv1 = build_skill_panel(
            &en,
            SkillType::Herbalism,
            skill_info(SkillType::Herbalism, 1, 0, Some(2000)),
            &context,
        );
        assert_eq!(
            plain_lines(&lv1),
            vec![
                "",
                "",
                "[]=====[] Herbalism []=====[]",
                "XP GAIN: Harvesting Plants & Crops",
                "LVL: 1 XP(0/2000)",
                "[]=====[] Sub-Skills []=====[]",
                "@??? @Double Drops @Green Thumb",
                "@??? @???",
                "[]=====[] Stats []=====[]",
                "Double Drop Chance: 1.00%",
                "Green Thumb Replant Chance: 1.00%",
                "Green Thumb Block Chance: 1.00%",
                "Shroom Thumb Chance: 0.00%",
                "Hylian Luck Chance: 0.00%",
            ]
        );
        let lv1_groups = hover_groups(&lv1);
        assert_eq!(
            tooltip_plain_lines(lv1_groups[0].1),
            vec!["???", "-=[LOCKED]=-", "", "Level Requirement: 10"]
        );
        assert_eq!(
            tooltip_plain_lines(lv1_groups[3].1),
            vec!["???", "-=[LOCKED]=-", "", "Level Requirement: 15"]
        );
        assert_eq!(
            tooltip_plain_lines(lv1_groups[4].1),
            vec!["???", "-=[LOCKED]=-", "", "Level Requirement: 10"]
        );

        // Level 50: all sub-skills unlocked and Green Terra in toggle mode (threshold Lv.47).
        let lv50_zh = build_skill_panel(
            &zh,
            SkillType::Herbalism,
            skill_info(SkillType::Herbalism, 50, 250, Some(2114)),
            &context,
        );
        assert!(plain_lines(&lv50_zh).contains(&"@大地绿意 @双倍掉落 @绿拇指".to_owned()));
        assert!(plain_lines(&lv50_zh).contains(&"@菌丝培育 @海拉鲁的幸运".to_owned()));
        assert!(plain_lines(&lv50_zh).contains(&"双倍掉落概率: 50.00%".to_owned()));
        assert!(plain_lines(&lv50_zh).contains(&"绿拇指自动补种概率: 50.00%".to_owned()));
        assert!(plain_lines(&lv50_zh).contains(&"绿拇指方块转化概率: 50.00%".to_owned()));
        assert!(plain_lines(&lv50_zh).contains(&"菌丝培育概率: 25.00%".to_owned()));
        assert!(plain_lines(&lv50_zh).contains(&"海拉鲁的幸运概率: 5.00%".to_owned()));
        assert!(plain_lines(&lv50_zh).contains(&"大地绿意持续时间: 切换模式".to_owned()));
    }

    #[test]
    fn renders_maces_panel_and_stats_in_english_and_chinese() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        // Level 1: both Cripple (unlock 5) and Crush (unlock 10) are locked.
        let lv1 = build_skill_panel(
            &en,
            SkillType::Maces,
            skill_info(SkillType::Maces, 1, 0, Some(1040)),
            &context,
        );
        assert!(plain_lines(&lv1).contains(&"@??? @???".to_owned()));
        assert!(plain_lines(&lv1).contains(&"Cripple Chance: 0.00%".to_owned()));
        assert!(
            plain_lines(&lv1).contains(&"Crush Bonus Damage: +0.00 (PvP) / +0.00 (PvE)".to_owned())
        );
        let lv1_groups = hover_groups(&lv1);
        assert_eq!(
            tooltip_plain_lines(lv1_groups[0].1),
            vec!["???", "-=[LOCKED]=-", "", "Level Requirement: 5"]
        );
        assert_eq!(
            tooltip_plain_lines(lv1_groups[1].1),
            vec!["???", "-=[LOCKED]=-", "", "Level Requirement: 10"]
        );

        // Level 50: Cripple = 0.10 + 45 * 0.0031 = 23.95%, Crush = 1.5 + 40 * 0.0375 = 3.00 (1.50 PvP).
        let lv50 = build_skill_panel(
            &en,
            SkillType::Maces,
            skill_info(SkillType::Maces, 50, 200, Some(2000)),
            &context,
        );
        assert!(plain_lines(&lv50).contains(&"@Cripple @Crush".to_owned()));
        assert!(plain_lines(&lv50).contains(&"Cripple Chance: 23.95%".to_owned()));
        assert!(plain_lines(&lv50).contains(
            &"Cripple Effect: Slowness II (1s PvP) / Slowness III (1.5s PvE)".to_owned()
        ));
        assert!(
            plain_lines(&lv50)
                .contains(&"Crush Bonus Damage: +1.50 (PvP) / +3.00 (PvE)".to_owned())
        );
        let lv50_groups = hover_groups(&lv50);
        assert_eq!(
            lv50_groups[0].0[1],
            StyledSpan::colored("Cripple", NamedColor::DarkAqua)
        );
        assert_eq!(
            tooltip_plain_lines(lv50_groups[0].1),
            vec![
                "Cripple",
                "Passive",
                "Description:",
                "Chance on mace hits to inflict Slowness on targets not already slowed.",
            ]
        );
        assert_eq!(
            tooltip_plain_lines(lv50_groups[1].1),
            vec![
                "Crush",
                "Passive",
                "Description:",
                "Adds flat bonus damage to mace hits, scaling with level and PvP multiplier.",
            ]
        );

        // Level 90: both Cripple (33.00%) and Crush (+2.25 PvP / +4.50 PvE) are at their configured caps.
        let lv90_zh = build_skill_panel(
            &zh,
            SkillType::Maces,
            skill_info(SkillType::Maces, 90, 0, Some(3000)),
            &context,
        );
        assert!(plain_lines(&lv90_zh).contains(&"@致残 @粉碎".to_owned()));
        assert!(plain_lines(&lv90_zh).contains(&"致残概率: 33.00%".to_owned()));
        assert!(
            plain_lines(&lv90_zh)
                .contains(&"致残效果: 缓慢 II（1s PvP）/ 缓慢 III（1.5s PvE）".to_owned())
        );
        assert!(
            plain_lines(&lv90_zh).contains(&"粉碎额外伤害: +2.25 (PvP) / +4.50 (PvE)".to_owned())
        );
    }

    #[test]
    fn renders_spears_panel_and_stats_in_english_and_chinese() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        // Level 1: Spear Mastery (unlock 5) is locked; Momentum (unlock 1) is unlocked at 5% / 2s.
        let lv1 = build_skill_panel(
            &en,
            SkillType::Spears,
            skill_info(SkillType::Spears, 1, 0, Some(1040)),
            &context,
        );
        assert!(plain_lines(&lv1).contains(&"@??? @Momentum".to_owned()));
        assert!(
            plain_lines(&lv1)
                .contains(&"Spear Mastery Bonus Damage: +0.00 (PvP) / +0.00 (PvE)".to_owned())
        );
        assert!(plain_lines(&lv1).contains(&"Momentum Chance: 5.00%".to_owned()));
        assert!(plain_lines(&lv1).contains(&"Momentum Effect: Speed III (2s)".to_owned()));
        let lv1_groups = hover_groups(&lv1);
        assert_eq!(
            tooltip_plain_lines(lv1_groups[0].1),
            vec!["???", "-=[LOCKED]=-", "", "Level Requirement: 5"]
        );
        assert_eq!(
            lv1_groups[1].0[1],
            StyledSpan::colored("Momentum", NamedColor::DarkAqua)
        );

        // Level 50: Spear Mastery = +1.75 PvE / +0.88 PvP (0.875 rounded to 2dp), Momentum = 29.50% / 11.8s.
        let lv50 = build_skill_panel(
            &en,
            SkillType::Spears,
            skill_info(SkillType::Spears, 50, 200, Some(2000)),
            &context,
        );
        assert!(plain_lines(&lv50).contains(&"@Spear Mastery @Momentum".to_owned()));
        assert!(
            plain_lines(&lv50)
                .contains(&"Spear Mastery Bonus Damage: +0.88 (PvP) / +1.75 (PvE)".to_owned())
        );
        assert!(plain_lines(&lv50).contains(&"Momentum Chance: 29.50%".to_owned()));
        assert!(plain_lines(&lv50).contains(&"Momentum Effect: Speed III (11.8s)".to_owned()));
        let lv50_groups = hover_groups(&lv50);
        assert_eq!(
            lv50_groups[0].0[1],
            StyledSpan::colored("Spear Mastery", NamedColor::DarkAqua)
        );
        assert_eq!(
            tooltip_plain_lines(lv50_groups[0].1),
            vec![
                "Spear Mastery",
                "Passive",
                "Description:",
                "Adds flat bonus damage to spear hits, scaling with level and PvP multiplier.",
            ]
        );
        assert_eq!(
            tooltip_plain_lines(lv50_groups[1].1),
            vec![
                "Momentum",
                "Passive",
                "Description:",
                "Chance on spear hits to grant Speed if you do not already have a Speed effect.",
            ]
        );

        // Level 100 (Chinese): both passives at cap (+1.60 PvP / +3.20 PvE, 50.00%, Speed III 20s).
        let lv100_zh = build_skill_panel(
            &zh,
            SkillType::Spears,
            skill_info(SkillType::Spears, 100, 0, None),
            &context,
        );
        assert!(plain_lines(&lv100_zh).contains(&"@长矛精通 @蓄势".to_owned()));
        assert!(
            plain_lines(&lv100_zh)
                .contains(&"长矛精通额外伤害: +1.60 (PvP) / +3.20 (PvE)".to_owned())
        );
        assert!(plain_lines(&lv100_zh).contains(&"蓄势概率: 50.00%".to_owned()));
        assert!(plain_lines(&lv100_zh).contains(&"蓄势效果: 速度 III（20s）".to_owned()));
    }

    #[test]
    fn renders_alchemy_panel_and_stats_in_english_and_chinese() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        // Level 1: Catalysis (unlock 10) is locked and speed stays 1.00x.
        let lv1 = build_skill_panel(
            &en,
            SkillType::Alchemy,
            skill_info(SkillType::Alchemy, 1, 0, Some(1040)),
            &context,
        );
        assert_eq!(
            plain_lines(&lv1),
            vec![
                "",
                "",
                "[]=====[] Alchemy []=====[]",
                "XP GAIN: Brewing Potions",
                "LVL: 1 XP(0/1040)",
                "[]=====[] Sub-Skills []=====[]",
                "@???",
                "[]=====[] Stats []=====[]",
                "Catalysis Speed: 1.00x",
            ]
        );
        let lv1_groups = hover_groups(&lv1);
        assert_eq!(
            tooltip_plain_lines(lv1_groups[0].1),
            vec!["???", "-=[LOCKED]=-", "", "Level Requirement: 10"]
        );

        // Level 10: Catalysis unlocks at 1.30x speed.
        let lv10 = build_skill_panel(
            &en,
            SkillType::Alchemy,
            skill_info(SkillType::Alchemy, 10, 50, Some(1500)),
            &context,
        );
        assert!(plain_lines(&lv10).contains(&"@Catalysis".to_owned()));
        assert!(plain_lines(&lv10).contains(&"Catalysis Speed: 1.30x".to_owned()));
        let lv10_groups = hover_groups(&lv10);
        assert_eq!(
            lv10_groups[0].0[1],
            StyledSpan::colored("Catalysis", NamedColor::DarkAqua)
        );
        assert_eq!(
            tooltip_plain_lines(lv10_groups[0].1),
            vec![
                "Catalysis",
                "Passive",
                "Description:",
                "Increases potion brewing speed in brewing stands you supply ingredients to.",
            ]
        );

        // Level 50: 2.50x speed.
        let lv50 = build_skill_panel(
            &en,
            SkillType::Alchemy,
            skill_info(SkillType::Alchemy, 50, 200, Some(2000)),
            &context,
        );
        assert!(plain_lines(&lv50).contains(&"Catalysis Speed: 2.50x".to_owned()));

        // Level 100 (Chinese): max 4.00x speed.
        let lv100_zh = build_skill_panel(
            &zh,
            SkillType::Alchemy,
            skill_info(SkillType::Alchemy, 100, 0, None),
            &context,
        );
        assert_eq!(
            plain_lines(&lv100_zh),
            vec![
                "",
                "",
                "[]=====[] 炼金 []=====[]",
                "经验来源: 酿造药水",
                "等级: 100 XP (满级)",
                "[]=====[] 子技能 []=====[]",
                "@催化",
                "[]=====[] 统计 []=====[]",
                "催化速度: 4.00x",
            ]
        );
        let lv100_groups = hover_groups(&lv100_zh);
        assert_eq!(
            tooltip_plain_lines(lv100_groups[0].1),
            vec![
                "催化",
                "被动",
                "描述:",
                "提升你手动放入原料的酿造台的药水酿造速度。",
            ]
        );
    }

    #[test]
    fn renders_axes_unarmed_acrobatics_and_forging_stats() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");

        let axes_panel = build_skill_panel(
            &en,
            SkillType::Axes,
            skill_info(SkillType::Axes, 50, 10, Some(2000)),
            &context,
        );
        let axes_lines = plain_lines(&axes_panel);
        assert!(axes_lines.contains(&"Critical Hit Chance: 18.75%".to_owned()));
        assert!(
            axes_lines.contains(&"Critical Hit Multiplier: 1.5x (PvP) / 2.0x (PvE)".to_owned())
        );
        assert!(axes_lines.contains(&"Armor Impact Durability: -150".to_owned()));

        let unarmed_lv99 = build_skill_panel(
            &en,
            SkillType::Unarmed,
            skill_info(SkillType::Unarmed, 99, 0, Some(3000)),
            &context,
        );
        assert!(plain_lines(&unarmed_lv99).contains(&"@Berserk @Bonus Damage @???".to_owned()));
        assert!(plain_lines(&unarmed_lv99).contains(&"Disarm Chance: 0.00%".to_owned()));

        let unarmed_lv100 = build_skill_panel(
            &en,
            SkillType::Unarmed,
            skill_info(SkillType::Unarmed, 100, 0, None),
            &context,
        );
        assert!(plain_lines(&unarmed_lv100).contains(&"@Berserk @Bonus Damage @Disarm".to_owned()));
        assert!(plain_lines(&unarmed_lv100).contains(&"Bonus Damage: +11.0".to_owned()));
        assert!(plain_lines(&unarmed_lv100).contains(&"Disarm Chance: 33.00%".to_owned()));

        let acrobatics_panel = build_skill_panel(
            &en,
            SkillType::Acrobatics,
            skill_info(SkillType::Acrobatics, 50, 0, Some(2000)),
            &context,
        );
        let acro_lines = plain_lines(&acrobatics_panel);
        assert!(acro_lines.contains(&"Fall Damage Reduction: 50.00% (-7 HP)".to_owned()));
        assert!(acro_lines.contains(&"Dodge Chance: 10.00%".to_owned()));

        let forging_lv39 = build_skill_panel(
            &en,
            SkillType::Forging,
            skill_info(SkillType::Forging, 39, 0, Some(2000)),
            &context,
        );
        assert!(plain_lines(&forging_lv39).contains(&"@Repair Mastery @???".to_owned()));
        assert!(plain_lines(&forging_lv39).contains(&"Double Repair Chance: 0.00%".to_owned()));
        assert_eq!(
            hover_groups(&forging_lv39)[0].0[1].color,
            Some(NamedColor::DarkAqua)
        );

        let forging_lv100 = build_skill_panel(
            &en,
            SkillType::Forging,
            skill_info(SkillType::Forging, 100, 0, None),
            &context,
        );
        assert!(
            plain_lines(&forging_lv100).contains(&"@Repair Mastery @Arcane Forging".to_owned())
        );
        assert!(plain_lines(&forging_lv100).contains(&"Repair Bonus: +200.00%".to_owned()));
        assert!(plain_lines(&forging_lv100).contains(&"Double Repair Chance: 100.00%".to_owned()));
        assert!(
            plain_lines(&forging_lv100).contains(&"Enchantment Upgrade Chance: 1.00%".to_owned())
        );
        assert_eq!(
            hover_groups(&forging_lv100)[0].0[1].color,
            Some(NamedColor::Gold)
        );
    }

    #[test]
    fn renders_child_skill_header_and_custom_stat_lines() {
        let progress = SkillHeaderProgress::Child {
            level: 35,
            parents: vec![("Mining".to_owned(), 40), ("Forging".to_owned(), 30)],
        };
        let sub_skills = vec![SubSkillEntry::Unlocked {
            name: "Fuel Efficiency".to_owned(),
            kind: SubSkillKind::Active,
            rank: None,
            is_max_rank: false,
            next_upgrade_level: None,
            description: "Furnaces burn longer.".to_owned(),
        }];
        let stats = vec![StatEntry::Custom("Burn Time Multiplier: 2.00x".to_owned())];

        let en = assemble_panel(
            &Messages::bundled("en_us"),
            "Smelting",
            &progress,
            &sub_skills,
            &stats,
        );
        assert_eq!(
            plain_lines(&en),
            vec![
                "",
                "",
                "[]=====[] Smelting []=====[]",
                "XP GAIN: Gains levels from Parent Skills",
                "Child Lv. 35: Mining(Lv.40), Forging(Lv.30)",
                "[]=====[] Sub-Skills []=====[]",
                "@Fuel Efficiency",
                "[]=====[] Stats []=====[]",
                "Burn Time Multiplier: 2.00x",
            ]
        );
        assert_eq!(
            hover_groups(&en)[0].1[1][0].color,
            Some(NamedColor::DarkRed)
        );

        let zh_progress = SkillHeaderProgress::Child {
            level: 35,
            parents: vec![("挖矿".to_owned(), 40), ("锻造".to_owned(), 30)],
        };
        let zh = assemble_panel(&Messages::bundled("zh_cn"), "熔炼", &zh_progress, &[], &[]);
        assert_eq!(
            plain_lines(&zh),
            vec![
                "",
                "",
                "[]=====[] 熔炼 []=====[]",
                "经验来源: 从主技能获取等级",
                "子等级 Lv.35 : 挖矿(Lv.40), 锻造(Lv.30)",
            ]
        );
    }

    #[test]
    fn renders_salvage_child_panel_across_unlock_thresholds() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        let info_lv1 = ChildSkillInfo {
            player_uuid: 1,
            skill_id: ChildSkillType::Salvage.id(),
            level: 1,
            parents: vec![(SkillType::Forging, 1)],
        };
        let panel_lv1 = build_child_skill_panel(&en, ChildSkillType::Salvage, &info_lv1, &context);
        assert_eq!(
            plain_lines(&panel_lv1),
            vec![
                "",
                "",
                "[]=====[] Salvage []=====[]",
                "XP GAIN: Gains levels from Parent Skills",
                "Child Lv. 1: Forging(Lv.1)",
                "[]=====[] Sub-Skills []=====[]",
                "@Scrap Collector @??? @???",
                "[]=====[] Stats []=====[]",
                "Max Material Yield: 25.00%",
                "Damaged Item Salvage: Unlocks at Lv.35",
                "Arcane Salvage (Full): 0.00%",
                "Arcane Salvage (Partial): 0.00%",
            ]
        );

        let info_lv100 = ChildSkillInfo {
            player_uuid: 1,
            skill_id: ChildSkillType::Salvage.id(),
            level: 100,
            parents: vec![(SkillType::Forging, 100)],
        };
        let panel_lv100 =
            build_child_skill_panel(&en, ChildSkillType::Salvage, &info_lv100, &context);
        assert!(
            plain_lines(&panel_lv100)
                .contains(&"@Scrap Collector @Advanced Salvage @Arcane Salvage".to_owned())
        );
        assert!(plain_lines(&panel_lv100).contains(&"Max Material Yield: 100.00%".to_owned()));
        assert!(plain_lines(&panel_lv100).contains(&"Damaged Item Salvage: Unlocked".to_owned()));
        assert!(plain_lines(&panel_lv100).contains(&"Arcane Salvage (Full): 35.00%".to_owned()));
        assert!(plain_lines(&panel_lv100).contains(&"Arcane Salvage (Partial): 20.00%".to_owned()));

        let zh_panel = build_child_skill_panel(&zh, ChildSkillType::Salvage, &info_lv100, &context);
        assert!(plain_lines(&zh_panel).contains(&"[]=====[] 拆解 []=====[]".to_owned()));
        assert!(plain_lines(&zh_panel).contains(&"子等级 Lv.100 : 锻造(Lv.100)".to_owned()));
        assert!(plain_lines(&zh_panel).contains(&"@废料收集 @高级拆解 @奥术拆解".to_owned()));
    }

    #[test]
    fn renders_smelting_child_panel_across_unlock_thresholds() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        // Level 1: Fuel Efficiency (unlock 10) is locked; Understanding the Art and Second Smelt are unlocked.
        let info_lv1 = ChildSkillInfo {
            player_uuid: 1,
            skill_id: ChildSkillType::Smelting.id(),
            level: 1,
            parents: vec![(SkillType::Mining, 1), (SkillType::Forging, 2)],
        };
        let panel_lv1 = build_child_skill_panel(&en, ChildSkillType::Smelting, &info_lv1, &context);
        assert_eq!(
            plain_lines(&panel_lv1),
            vec![
                "",
                "",
                "[]=====[] Smelting []=====[]",
                "XP GAIN: Gains levels from Parent Skills",
                "Child Lv. 1: Mining(Lv.1), Forging(Lv.2)",
                "[]=====[] Sub-Skills []=====[]",
                "@Understanding the Art @??? @Second Smelt",
                "[]=====[] Stats []=====[]",
                "Furnace XP Multiplier: 1.03x",
                "Fuel Efficiency: 1.00x",
                "Second Smelt Chance: 1.00%",
            ]
        );
        let lv1_groups = hover_groups(&panel_lv1);
        assert_eq!(
            tooltip_plain_lines(lv1_groups[1].1),
            vec!["???", "-=[LOCKED]=-", "", "Level Requirement: 10"]
        );

        // Level 50: all sub-skills unlocked.
        let info_lv50 = ChildSkillInfo {
            player_uuid: 1,
            skill_id: ChildSkillType::Smelting.id(),
            level: 50,
            parents: vec![(SkillType::Mining, 60), (SkillType::Forging, 40)],
        };
        let panel_lv50 =
            build_child_skill_panel(&en, ChildSkillType::Smelting, &info_lv50, &context);
        assert!(
            plain_lines(&panel_lv50)
                .contains(&"@Understanding the Art @Fuel Efficiency @Second Smelt".to_owned())
        );
        assert!(plain_lines(&panel_lv50).contains(&"Furnace XP Multiplier: 2.50x".to_owned()));
        assert!(plain_lines(&panel_lv50).contains(&"Fuel Efficiency: 2.50x".to_owned()));
        assert!(plain_lines(&panel_lv50).contains(&"Second Smelt Chance: 50.00%".to_owned()));

        // Level 100 in Chinese.
        let info_lv100 = ChildSkillInfo {
            player_uuid: 1,
            skill_id: ChildSkillType::Smelting.id(),
            level: 100,
            parents: vec![(SkillType::Mining, 100), (SkillType::Forging, 100)],
        };
        let panel_zh =
            build_child_skill_panel(&zh, ChildSkillType::Smelting, &info_lv100, &context);
        assert_eq!(
            plain_lines(&panel_zh),
            vec![
                "",
                "",
                "[]=====[] 冶炼 []=====[]",
                "经验来源: 从主技能获取等级",
                "子等级 Lv.100 : 挖矿(Lv.100), 锻造(Lv.100)",
                "[]=====[] 子技能 []=====[]",
                "@冶炼之道 @燃料增效 @二次冶炼",
                "[]=====[] 统计 []=====[]",
                "熔炉经验倍率: 4.00x",
                "燃料燃烧倍率: 4.00x",
                "二次冶炼概率: 100.00%",
            ]
        );
    }

    #[test]
    fn renders_excavation_panel_across_unlocks_and_toggle_mode() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        let panel_lv1 = build_skill_panel(
            &en,
            SkillType::Excavation,
            skill_info(SkillType::Excavation, 1, 40, Some(2000)),
            &context,
        );
        assert_eq!(
            plain_lines(&panel_lv1),
            vec![
                "",
                "",
                "[]=====[] Excavation []=====[]",
                "XP GAIN: Digging Soil & Sediment with a Shovel",
                "LVL: 1 XP(40/2000)",
                "[]=====[] Sub-Skills []=====[]",
                "@??? @Archaeology",
                "[]=====[] Stats []=====[]",
                "Unlocked Treasures: 1 / 20 (Next: Lv.3)",
            ]
        );
        let lv1_groups = hover_groups(&panel_lv1);
        assert_eq!(
            tooltip_plain_lines(lv1_groups[0].1),
            vec!["???", "-=[LOCKED]=-", "", "Level Requirement: 10"]
        );

        let panel_lv10 = build_skill_panel(
            &en,
            SkillType::Excavation,
            skill_info(SkillType::Excavation, 10, 0, Some(2000)),
            &context,
        );
        assert!(plain_lines(&panel_lv10).contains(&"@Giga Drill Breaker @Archaeology".to_owned()));
        assert!(plain_lines(&panel_lv10).contains(&"Giga Drill Breaker Length: 13s".to_owned()));
        assert!(
            plain_lines(&panel_lv10)
                .contains(&"Giga Drill Breaker Bonuses: 3.0x Treasure / 3.0x XP".to_owned())
        );

        let panel_lv54 = build_skill_panel(
            &en,
            SkillType::Excavation,
            skill_info(SkillType::Excavation, 54, 120, Some(2131)),
            &context,
        );
        assert!(
            plain_lines(&panel_lv54)
                .contains(&"Unlocked Treasures: 16 / 20 (Next: Lv.75)".to_owned())
        );
        assert!(plain_lines(&panel_lv54).contains(&"Giga Drill Breaker Length: Toggle".to_owned()));

        let panel_lv100_zh = build_skill_panel(
            &zh,
            SkillType::Excavation,
            skill_info(SkillType::Excavation, 100, 0, None),
            &context,
        );
        assert_eq!(
            plain_lines(&panel_lv100_zh),
            vec![
                "",
                "",
                "[]=====[] 挖掘 []=====[]",
                "经验来源: 使用铲子挖掘泥土、沙砾等方块",
                "等级: 100 XP (满级)",
                "[]=====[] 子技能 []=====[]",
                "@超级钻头 @考古学",
                "[]=====[] 统计 []=====[]",
                "已解锁宝藏: 20 / 20",
                "超级钻头持续时间: 切换模式",
                "超级钻头加成: 3.0倍 宝藏概率 / 3.0倍 方块经验",
            ]
        );
    }

    #[test]
    fn renders_taming_panel_in_english_and_chinese() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        let panel_en = build_skill_panel(
            &en,
            SkillType::Taming,
            skill_info(SkillType::Taming, 1, 250, Some(2000)),
            &context,
        );
        assert_eq!(
            plain_lines(&panel_en),
            vec![
                "",
                "",
                "[]=====[] Taming []=====[]",
                "XP GAIN: Taming Animals & Pet Combat",
                "LVL: 1 XP(250/2000)",
            ]
        );

        let panel_zh = build_skill_panel(
            &zh,
            SkillType::Taming,
            skill_info(SkillType::Taming, 100, 0, None),
            &context,
        );
        assert_eq!(
            plain_lines(&panel_zh),
            vec![
                "",
                "",
                "[]=====[] 驯兽 []=====[]",
                "经验来源: 驯服生物与宠物战斗",
                "等级: 100 XP (满级)",
            ]
        );
    }

    #[test]
    fn renders_archery_panel_in_english_and_chinese() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        let panel_en = build_skill_panel(
            &en,
            SkillType::Archery,
            skill_info(SkillType::Archery, 1, 120, Some(2000)),
            &context,
        );
        assert_eq!(
            plain_lines(&panel_en),
            vec![
                "",
                "",
                "[]=====[] Archery []=====[]",
                "XP GAIN: Hitting Targets with Bows",
                "LVL: 1 XP(120/2000)",
            ]
        );

        let panel_zh = build_skill_panel(
            &zh,
            SkillType::Archery,
            skill_info(SkillType::Archery, 100, 0, None),
            &context,
        );
        assert_eq!(
            plain_lines(&panel_zh),
            vec![
                "",
                "",
                "[]=====[] 箭术 []=====[]",
                "经验来源: 使用弓射箭命中目标",
                "等级: 100 XP (满级)",
            ]
        );
    }

    #[test]
    fn renders_crossbows_panel_in_english_and_chinese() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        let panel_en = build_skill_panel(
            &en,
            SkillType::Crossbows,
            skill_info(SkillType::Crossbows, 1, 120, Some(2000)),
            &context,
        );
        assert_eq!(
            plain_lines(&panel_en),
            vec![
                "",
                "",
                "[]=====[] Crossbows []=====[]",
                "XP GAIN: Hitting Targets with Crossbows",
                "LVL: 1 XP(120/2000)",
            ]
        );

        let panel_zh = build_skill_panel(
            &zh,
            SkillType::Crossbows,
            skill_info(SkillType::Crossbows, 100, 0, None),
            &context,
        );
        assert_eq!(
            plain_lines(&panel_zh),
            vec![
                "",
                "",
                "[]=====[] 弩术 []=====[]",
                "经验来源: 使用弩射箭命中目标",
                "等级: 100 XP (满级)",
            ]
        );
    }

    #[test]
    fn renders_tridents_panel_in_english_and_chinese() {
        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        let panel_en = build_skill_panel(
            &en,
            SkillType::Tridents,
            skill_info(SkillType::Tridents, 1, 120, Some(2000)),
            &context,
        );
        assert_eq!(
            plain_lines(&panel_en),
            vec![
                "",
                "",
                "[]=====[] Tridents []=====[]",
                "XP GAIN: Attacking & Throwing Tridents",
                "LVL: 1 XP(120/2000)",
            ]
        );

        let panel_zh = build_skill_panel(
            &zh,
            SkillType::Tridents,
            skill_info(SkillType::Tridents, 100, 0, None),
            &context,
        );
        assert_eq!(
            plain_lines(&panel_zh),
            vec![
                "",
                "",
                "[]=====[] 三叉戟 []=====[]",
                "经验来源: 使用三叉戟近战挥击或投掷命中目标",
                "等级: 100 XP (满级)",
            ]
        );
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_skill_panel_render() {
        use std::hint::black_box;
        use std::time::Instant;

        let configs = test_configs();
        let context = configs.as_context();
        let en = Messages::bundled("en_us");
        let zh = Messages::bundled("zh_cn");

        let start = Instant::now();
        let mut total_lines = 0usize;
        for i in 0u32..3_000 {
            let messages = if i % 2 == 0 { &zh } else { &en };
            let level = (i % 100) + 1;
            let slot = (i as usize) % (SkillType::COUNT + ChildSkillType::COUNT);
            if slot < SkillType::COUNT {
                let skill = SkillType::ALL[slot];
                let required = (level < 100).then_some(2000 + level * 20);
                let panel = build_skill_panel(
                    messages,
                    skill,
                    skill_info(skill, level, (i * 13) % 2000, required),
                    &context,
                );
                total_lines += panel.lines.len();
            } else {
                let child = ChildSkillType::ALL[slot - SkillType::COUNT];
                let parents = child
                    .parents()
                    .iter()
                    .map(|&parent| (parent, level))
                    .collect();
                let info = ChildSkillInfo {
                    player_uuid: u128::from((i % 300) + 1),
                    skill_id: child.id(),
                    level,
                    parents,
                };
                let panel = build_child_skill_panel(messages, child, &info, &context);
                total_lines += panel.lines.len();
            }
        }
        black_box(total_lines);
        println!(
            "[BENCH] skill_panel_300ccu_3000_renders_14skills: {:?} (lines={})",
            start.elapsed(),
            total_lines
        );
    }
}
