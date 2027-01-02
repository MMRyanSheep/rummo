//! Dev-only `/rummo debug mana` commands (compiled only when `debug_assertions` is enabled).

use std::time::Duration;

use pumpkin_plugin_api::command::{
    Arg, ArgumentType, CommandError, CommandNode, CommandSender, ConsumedArgs,
};
use pumpkin_plugin_api::command_wit::{Number, PermissionLevel as CommandPermissionLevel};
use pumpkin_plugin_api::commands::CommandHandler;
use pumpkin_plugin_api::common::RgbColor;
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::{Player, Server};

use super::{CellManaSnapshot, ManaAreaSample, ManaPhase};

pub(crate) const PERMISSION: &str = "rummo:commands.debug.mana";
pub(crate) const PERMISSION_DESCRIPTION: &str = "Inspect and test the ambient mana grid (dev only)";

const DEFAULT_MAP_RADIUS: i32 = 5;
const MIN_MAP_RADIUS: i32 = 1;
const MAX_MAP_RADIUS: i32 = 10;
const MAX_CONSUME_AMOUNT: f64 = 1_000_000.0;
const MAX_COOLDOWN_SECS: f64 = 86_400.0;

const HEADER_COLOR: RgbColor = RgbColor {
    r: 110,
    g: 215,
    b: 255,
};
const LABEL_COLOR: RgbColor = RgbColor {
    r: 180,
    g: 180,
    b: 180,
};
const VALUE_COLOR: RgbColor = RgbColor {
    r: 245,
    g: 245,
    b: 245,
};

/// Builds the `/rummo debug` command subtree containing all mana debug subcommands.
pub(crate) fn node() -> CommandNode {
    let cooldown_arg = CommandNode::argument(
        "cooldown_secs",
        &ArgumentType::Double((Some(0.0), Some(MAX_COOLDOWN_SECS))),
    )
    .execute(ConsumeMana { has_cooldown: true });

    let consume_node = CommandNode::literal("consume").then(
        CommandNode::argument(
            "amount",
            &ArgumentType::Double((Some(0.0), Some(MAX_CONSUME_AMOUNT))),
        )
        .execute(ConsumeMana {
            has_cooldown: false,
        })
        .then(cooldown_arg),
    );

    let reset_node = CommandNode::literal("reset").execute(ResetMana);

    let map_radius_arg = CommandNode::argument(
        "radius",
        &ArgumentType::Integer((Some(MIN_MAP_RADIUS), Some(MAX_MAP_RADIUS))),
    )
    .execute(MapMana { has_radius: true });

    let map_node = CommandNode::literal("map")
        .execute(MapMana { has_radius: false })
        .then(map_radius_arg);

    let mana_node = CommandNode::literal("mana")
        .execute(InspectMana)
        .then(consume_node)
        .then(reset_node)
        .then(map_node);

    CommandNode::literal("debug").then(mana_node)
}

async fn require_debug_player(sender: &CommandSender) -> Result<Player, CommandError> {
    if !sender.has_permission_level(CommandPermissionLevel::Two)
        || !sender.has_permission(PERMISSION.to_owned()).await
    {
        return Err(command_failure(
            "This debug command requires OP level 2 and rummo:commands.debug.mana.",
        ));
    }
    sender
        .as_player()
        .ok_or_else(|| command_failure("Only players can run /rummo debug mana."))
}

fn player_block_xz(player: &Player) -> (i32, i32) {
    let (x, _y, z) = player.get_position();
    (x.floor() as i32, z.floor() as i32)
}

fn command_failure(message: &str) -> CommandError {
    CommandError::CommandFailed(TextComponent::text(message))
}

fn read_f64_arg(args: &ConsumedArgs, name: &str, min: f64, max: f64) -> Result<f64, CommandError> {
    match args.get_value(name) {
        Arg::Num(Ok(Number::Float64(value)))
            if value.is_finite() && (min..=max).contains(&value) =>
        {
            Ok(value)
        }
        Arg::Num(Ok(Number::Float32(value)))
            if value.is_finite() && (min..=max).contains(&f64::from(value)) =>
        {
            Ok(f64::from(value))
        }
        _ => Err(command_failure(&format!(
            "Invalid `{name}`: enter a number from {min} to {max}."
        ))),
    }
}

fn read_i32_arg(args: &ConsumedArgs, name: &str, min: i32, max: i32) -> Result<i32, CommandError> {
    match args.get_value(name) {
        Arg::Num(Ok(Number::Int32(value))) if (min..=max).contains(&value) => Ok(value),
        _ => Err(command_failure(&format!(
            "Invalid `{name}`: enter an integer from {min} to {max}."
        ))),
    }
}

struct InspectMana;

impl CommandHandler for InspectMana {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let player = require_debug_player(&sender).await?;
        let world = player.get_world();
        let (bx, bz) = player_block_xz(&player);
        let info = super::debug_inspect_at(&world, bx, bz);
        let snap = info.snapshot;
        let (x0, x1) = info.config.cell_block_span(snap.cx);
        let (z0, z1) = info.config.cell_block_span(snap.cz);
        let pct = snap.fill_ratio() * 100.0;

        let msg = TextComponent::text("[Mana Debug] ")
            .color_rgb(HEADER_COLOR)
            .add_child(
                TextComponent::text(&format!("{} ({})", info.world_id, info.dimension))
                    .color_rgb(VALUE_COLOR),
            )
            .add_child(line(
                "Cell",
                &format!(
                    "({}, {})  blocks X[{x0}..{x1}] Z[{z0}..{z1}]  size={}",
                    snap.cx, snap.cz, info.config.cell_size
                ),
            ))
            .add_child(line("Seed", &format!("0x{:016x}", snap.world_seed)))
            .add_child(line(
                "Mana",
                &format!(
                    "{:.1} / {:.1} ({:.1}%)  |  Regen Multiplier: {:.2}x",
                    snap.current_mana, snap.base_mana, pct, snap.regen_multiplier
                ),
            ))
            .add_child(line(
                "Phase",
                &format!(
                    "{}  |  ETA to full: {}",
                    format_phase(snap.phase),
                    format_duration(snap.eta_to_full)
                ),
            ))
            .add_child(line(
                "Memory",
                &format!("{} active cell(s)", info.active_cells),
            ));

        sender.send_message(msg);
        Ok(0)
    }
}

struct ConsumeMana {
    has_cooldown: bool,
}

impl CommandHandler for ConsumeMana {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let player = require_debug_player(&sender).await?;
        let amount = read_f64_arg(&args, "amount", 0.0, MAX_CONSUME_AMOUNT)? as f32;
        let cooldown = if self.has_cooldown {
            let secs = read_f64_arg(&args, "cooldown_secs", 0.0, MAX_COOLDOWN_SECS)?;
            Some(Duration::from_secs_f64(secs))
        } else {
            None
        };

        let world = player.get_world();
        let (bx, bz) = player_block_xz(&player);
        let outcome = super::drain_at(&world, bx, bz, amount, cooldown);
        let snap = outcome.snapshot;
        let active = super::active_cell_count();

        let msg = TextComponent::text("[Mana Debug] ")
            .color_rgb(HEADER_COLOR)
            .add_child(
                TextComponent::text(&format!(
                    "Drained {:.1} mana at cell ({}, {})",
                    outcome.drained, snap.cx, snap.cz
                ))
                .color_rgb(VALUE_COLOR),
            )
            .add_child(line(
                "Now",
                &format!(
                    "{:.1} / {:.1} ({:.1}%)  |  Multiplier: {:.2}x",
                    snap.current_mana,
                    snap.base_mana,
                    snap.fill_ratio() * 100.0,
                    snap.regen_multiplier
                ),
            ))
            .add_child(line(
                "Phase",
                &format!(
                    "{}  |  ETA: {}  |  Active: {active}",
                    format_phase(snap.phase),
                    format_duration(snap.eta_to_full)
                ),
            ));

        sender.send_message(msg);
        Ok(0)
    }
}

struct ResetMana;

impl CommandHandler for ResetMana {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let player = require_debug_player(&sender).await?;
        let world = player.get_world();
        let (bx, bz) = player_block_xz(&player);
        let snap = super::reset_at(&world, bx, bz);

        let msg = TextComponent::text("[Mana Debug] ")
            .color_rgb(HEADER_COLOR)
            .add_child(
                TextComponent::text(&format!(
                    "Reset cell ({}, {}) to full: {:.1} / {:.1} ({:.2}x)",
                    snap.cx, snap.cz, snap.current_mana, snap.base_mana, snap.regen_multiplier
                ))
                .color_rgb(VALUE_COLOR),
            );
        sender.send_message(msg);
        Ok(0)
    }
}

struct MapMana {
    has_radius: bool,
}

impl CommandHandler for MapMana {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let player = require_debug_player(&sender).await?;
        let radius = if self.has_radius {
            read_i32_arg(&args, "radius", MIN_MAP_RADIUS, MAX_MAP_RADIUS)?
        } else {
            DEFAULT_MAP_RADIUS
        };

        let world = player.get_world();
        let (bx, bz) = player_block_xz(&player);
        let sample = super::debug_sample_area(&world, bx, bz, radius);
        sender.send_message(render_heatmap(&sample));
        Ok(0)
    }
}

fn line(label: &str, value: &str) -> TextComponent {
    TextComponent::text(&format!("\n  {label}: "))
        .color_rgb(LABEL_COLOR)
        .add_child(TextComponent::text(value).color_rgb(VALUE_COLOR))
}

fn render_heatmap(sample: &ManaAreaSample) -> TextComponent {
    let diameter = (sample.radius * 2 + 1) as usize;
    let span_blocks = i64::from(sample.config.cell_size) * (i64::from(sample.radius) * 2 + 1);
    let max_mana = sample.config.max_base_mana.max(1.0);

    let mut min_seen = f32::INFINITY;
    let mut max_seen = f32::NEG_INFINITY;
    for cell in &sample.cells {
        min_seen = min_seen.min(cell.current_mana);
        max_seen = max_seen.max(cell.current_mana);
    }

    let mut msg = TextComponent::text("[Mana Map] ")
        .color_rgb(HEADER_COLOR)
        .add_child(
            TextComponent::text(&format!(
                "{} ({}) center=({}, {}) r={} (~{span_blocks}x{span_blocks} blocks, N=up)",
                sample.world_id,
                sample.dimension,
                sample.center_cx,
                sample.center_cz,
                sample.radius
            ))
            .color_rgb(VALUE_COLOR),
        );

    for row in 0..diameter {
        msg = msg.add_text("\n  ");
        for col in 0..diameter {
            let cell = sample.cells[row * diameter + col];
            let is_center = cell.cx == sample.center_cx && cell.cz == sample.center_cz;
            let glyph = cell_glyph(cell, is_center);
            let ratio = (cell.current_mana / max_mana).clamp(0.0, 1.0);
            msg = msg.add_child(TextComponent::text(glyph).color_rgb(heatmap_color(ratio)));
        }
    }

    msg.add_child(line(
        "Range",
        &format!(
            "shown {:.0}..{:.0} (config {:.0}..{:.0})  |  ◆=you  ▪=active  ■=full  |  seed=0x{:016x}",
            min_seen,
            max_seen,
            sample.config.min_base_mana,
            sample.config.max_base_mana,
            sample.world_seed
        ),
    ))
}

fn cell_glyph(cell: CellManaSnapshot, is_center: bool) -> &'static str {
    if is_center {
        "◆ "
    } else if matches!(cell.phase, ManaPhase::Full) {
        "■ "
    } else {
        "▪ "
    }
}

fn format_phase(phase: ManaPhase) -> String {
    match phase {
        ManaPhase::Full => "Full".to_owned(),
        ManaPhase::Cooldown { remaining } => {
            format!("Cooldown ({} left)", format_duration(remaining))
        }
        ManaPhase::Recovering { rate_per_sec } => {
            format!("Recovering (+{rate_per_sec:.2}/s)")
        }
    }
}

fn format_duration(duration: Duration) -> String {
    let total_secs = duration.as_secs_f64();
    if total_secs < 60.0 {
        return format!("{total_secs:.1}s");
    }
    let whole_secs = duration.as_secs();
    let minutes = whole_secs / 60;
    let seconds = whole_secs % 60;
    format!("{minutes}m {seconds}s")
}

/// Maps normalized mana density `0.0..=1.0` to an intuitive 5-stop RGB heatmap gradient:
/// dark red -> orange -> yellow -> cyan -> bright violet.
fn heatmap_color(t: f32) -> RgbColor {
    const STOPS: [(f32, [u8; 3]); 5] = [
        (0.00, [175, 40, 40]),
        (0.25, [235, 135, 45]),
        (0.50, [245, 225, 85]),
        (0.75, [70, 210, 235]),
        (1.00, [195, 110, 255]),
    ];

    let clamped = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    for window in STOPS.windows(2) {
        let (t0, c0) = window[0];
        let (t1, c1) = window[1];
        if clamped <= t1 {
            let local = (clamped - t0) / (t1 - t0);
            return RgbColor {
                r: lerp_u8(c0[0], c1[0], local),
                g: lerp_u8(c0[1], c1[1], local),
                b: lerp_u8(c0[2], c1[2], local),
            };
        }
    }
    let last = STOPS[STOPS.len() - 1].1;
    RgbColor {
        r: last[0],
        g: last[1],
        b: last[2],
    }
}

#[inline]
fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    let value = f32::from(a) + (f32::from(b) - f32::from(a)) * t.clamp(0.0, 1.0);
    value.round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_durations_and_phases_clearly() {
        assert_eq!(format_duration(Duration::ZERO), "0.0s");
        assert_eq!(format_duration(Duration::from_millis(4_500)), "4.5s");
        assert_eq!(format_duration(Duration::from_secs(125)), "2m 5s");
        assert_eq!(format_phase(ManaPhase::Full), "Full");
        assert_eq!(
            format_phase(ManaPhase::Cooldown {
                remaining: Duration::from_secs(12),
            }),
            "Cooldown (12.0s left)"
        );
        assert_eq!(
            format_phase(ManaPhase::Recovering { rate_per_sec: 1.5 }),
            "Recovering (+1.50/s)"
        );
    }

    #[test]
    fn heatmap_color_handles_endpoints_and_non_finite_values() {
        let low = heatmap_color(0.0);
        let high = heatmap_color(1.0);
        assert_eq!((low.r, low.g, low.b), (175, 40, 40));
        assert_eq!((high.r, high.g, high.b), (195, 110, 255));
        let nan_color = heatmap_color(f32::NAN);
        assert_eq!((nan_color.r, nan_color.g, nan_color.b), (175, 40, 40));
    }
}
