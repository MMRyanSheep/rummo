# Boss bars

Each player has one bar showing the skill they last gained experience in. There is no per-tick task: the plugin wakes only
when there is something to render or hide.

| File in `src/ui/` | Responsibility |
| --- | --- |
| `bossbar_manager.rs` | Per-player state, `bossbar.toml`, and the wrapper around the host's bar |
| `bossbar_scheduler.rs` | Schedules the next wakeup |
| `bossbar_render.rs` | Formats the text and updates the bars that are due |

## Update cycle

1. `experience_updated` marks the player dirty and pushes back the time their bar is hidden.
2. The first update starts a 4-tick delay (`RENDER_DELAY_TICKS`). Updates that arrive meanwhile join the same render.
3. The scheduler wakes at the earlier of the next render and the next hide.
4. A wakeup hides bars that have been idle for 5 seconds (`HIDE_AFTER`), renders dirty ones and schedules the next wakeup.

## Invariants

- Only one wakeup runs at a time (`running`), and superseded tasks are ignored through the generation number.
- A dirty entry is cleared only if it is unchanged after rendering, so an update during a render is not lost.
- Check `is_current_bar` after an await: the player may have reconnected and received a new bar.
- Title and progress are sent only when they visibly change.
