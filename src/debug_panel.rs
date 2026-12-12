//! The debug panel in the bottom-left corner, which F3 shows and hides: how the simulation is
//! doing, its clock, and what became of the latest version of each of its data files. A new
//! problem with a file shows the panel.
//!
//! P stops the clock and starts it again, and N runs one Tick while it is stopped. The panel's
//! buttons do the same while Alt holds the cursor free. While the World is paused, the clock
//! can't be changed: it stays as it was, to carry on as before once the World resumes.

pub mod console;

use std::collections::VecDeque;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

use crate::input_policy::{InputPanel, InputPolicy};
use crate::player::Gravity;
use crate::readout::group_thousands;
use crate::render::FluidEffects;
use crate::session::{Play, Session, SessionSystems};
use crate::sim_bridge::{SimBridge, SimCommand, SimReport, TickRate};
use crate::sim_files::{FileStatus, SimFileStatus};

/// Shows and hides the panel. Like the clock's keys, it is fixed: Settings can't rebind it, or
/// bind anything else to it (`crate::settings::FIXED_SHORTCUTS`).
pub const PANEL_KEY: KeyCode = KeyCode::F3;
/// Stops the simulation's clock, and starts it again.
pub const CLOCK_KEY: KeyCode = KeyCode::KeyP;
/// Runs one Tick while the clock is stopped.
pub const STEP_KEY: KeyCode = KeyCode::KeyN;

/// How wide the panel's text runs before it wraps, in points, so a long error message doesn't
/// stretch the panel across the screen.
const PANEL_WIDTH: f32 = 320.0;

/// The debug panel, and the keys for the simulation's clock, while a World is open. Needs the
/// session, the input policy, the sim bridge, the simulation files, and `EguiPlugin`.
pub struct DebugPanelPlugin;

impl Plugin for DebugPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DebugPanel>()
            .init_resource::<SimClock>()
            // The console's log and history last for the app run, across Worlds.
            .init_resource::<Console>()
            // Each World's clock starts running.
            .add_systems(
                OnEnter(Session::Open),
                (|mut clock: ResMut<SimClock>| *clock = SimClock::default())
                    .in_set(SessionSystems::Build),
            )
            .add_systems(
                Update,
                (
                    (
                        toggle_panel.run_if(in_state(Session::Open)),
                        use_clock_keys.run_if(in_state(Play::Running)),
                    )
                        .run_if(crate::input_policy::gameplay_input),
                    show_new_problems.run_if(resource_changed::<SimFileStatus>),
                ),
            )
            .add_systems(
                EguiPrimaryContextPass,
                (draw_panel, draw_console).run_if(in_state(Session::Open)),
            );
    }
}

/// Whether the debug panel is shown.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DebugPanel {
    pub shown: bool,
}

/// Whether the simulation's clock is stopped, as the debug panel last set it. It starts running.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SimClock {
    pub paused: bool,
}

/// What the player asks of the simulation's clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClockAction {
    Pause,
    Resume,
    Step,
}

/// The simulation's clock, as the panel and the keys control it, while the World runs.
#[derive(SystemParam)]
struct Clock<'w> {
    state: ResMut<'w, SimClock>,
    bridge: Res<'w, SimBridge>,
    play: Res<'w, State<Play>>,
}

impl Clock<'_> {
    fn paused(&self) -> bool {
        self.state.paused
    }

    /// Whether the clock can be changed: only while the World runs.
    fn usable(&self) -> bool {
        *self.play.get() == Play::Running
    }

    fn apply(&mut self, action: ClockAction) {
        if !self.usable() {
            return;
        }
        let command = match action {
            ClockAction::Pause => {
                self.state.paused = true;
                SimCommand::Pause
            }
            ClockAction::Resume => {
                self.state.paused = false;
                SimCommand::Resume
            }
            ClockAction::Step => SimCommand::Step,
        };
        self.bridge.send(command);
    }
}

fn toggle_panel(keys: Res<ButtonInput<KeyCode>>, mut panel: ResMut<DebugPanel>) {
    if keys.just_pressed(PANEL_KEY) {
        panel.shown = !panel.shown;
    }
}

/// P stops or starts the clock; N runs one Tick while it is stopped.
fn use_clock_keys(keys: Res<ButtonInput<KeyCode>>, mut clock: Clock) {
    if keys.just_pressed(CLOCK_KEY) {
        clock.apply(if clock.paused() {
            ClockAction::Resume
        } else {
            ClockAction::Pause
        });
    }
    if keys.just_pressed(STEP_KEY) && clock.paused() {
        clock.apply(ClockAction::Step);
    }
}

/// Shows the panel when a file's latest version is rejected for a new reason.
fn show_new_problems(
    status: Res<SimFileStatus>,
    mut before: Local<SimFileStatus>,
    mut panel: ResMut<DebugPanel>,
) {
    let new_problem = status
        .files()
        .into_iter()
        .zip(before.files())
        .any(|((_, now), (_, then))| matches!(now, FileStatus::Rejected(_)) && now != then);
    if new_problem {
        panel.shown = true;
    }
    *before = status.clone();
}

/// Draws the panel while it is shown. During gameplay, with the cursor captured, clicks pass
/// through it, as they do through the god tools' palette. While the World is paused, its clock
/// buttons are greyed out.
fn draw_panel(
    mut contexts: EguiContexts,
    panel: Res<DebugPanel>,
    report: Res<SimReport>,
    (rate, daylight, gravity): (
        Res<TickRate>,
        Res<crate::daylight::DaylightClock>,
        Res<Gravity>,
    ),
    files: Res<SimFileStatus>,
    mut clock: Clock,
    policy: Res<InputPolicy>,
) -> Result {
    if !panel.shown {
        return Ok(());
    }
    if policy.panel.is_some() {
        return Ok(());
    }
    let compact = contexts.ctx_mut()?.viewport_rect().height() < 500.;
    let captured = policy.gameplay;
    let world_runs = clock.usable();
    let mut action = None;
    egui::Window::new("Simulation")
        .max_height(if compact {
            150.
        } else {
            contexts.ctx_mut()?.viewport_rect().height() - 80.
        })
        .vscroll(true)
        .anchor(
            egui::Align2::LEFT_BOTTOM,
            [8., if compact { -87. } else { -8. }],
        )
        .resizable(false)
        .collapsible(false)
        .interactable(!captured)
        .show(contexts.ctx_mut()?, |ui| {
            ui.set_max_width(PANEL_WIDTH);
            let mut minutes =
                daylight.local_tick(report.tick) * 1440 / crate::daylight::TICKS_PER_DAY;
            let slider = egui::Slider::new(&mut minutes, 0..=1439)
                .text("Local time")
                .custom_formatter(|value, _| {
                    format!("{:02}:{:02}", value as u64 / 60, value as u64 % 60)
                });
            if ui.add_enabled(world_runs, slider).changed() {
                clock.bridge.send(SimCommand::Console(
                    console::WorkerControl::Time(Some(minutes as u32)),
                    None,
                ));
            }
            stats_grid(ui, &report, rate.0, clock.paused(), gravity.0);
            ui.horizontal(|ui| {
                let running = !clock.paused();
                for (label, enabled, chosen) in [
                    ("Pause (P)", running, ClockAction::Pause),
                    ("Resume (P)", !running, ClockAction::Resume),
                    ("Step (N)", !running, ClockAction::Step),
                ] {
                    let button = egui::Button::new(label);
                    if ui.add_enabled(world_runs && enabled, button).clicked() {
                        action = Some(chosen);
                    }
                }
            });
            if !world_runs {
                ui.weak("The World is paused. Its clock carries on as it was once it resumes.");
            }
            ui.separator();
            for (path, status) in files.files() {
                match status {
                    FileStatus::AsStarted => ui.weak(format!("{path}: as the World started")),
                    FileStatus::Applied { tick } => ui.label(format!(
                        "{path}: reloaded at Tick {}",
                        group_thousands(&tick.to_string())
                    )),
                    FileStatus::Rejected(message) => ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!("{path}: {message}. The simulation keeps the version before."),
                    ),
                };
            }
        });
    if let Some(action) = action {
        clock.apply(action);
    }
    Ok(())
}

/// Rows for the clock, the Ticks, Mass and the Chunks.
fn stats_grid(
    ui: &mut egui::Ui,
    report: &SimReport,
    ticks_per_second: f64,
    paused: bool,
    gravity: f32,
) {
    let stats = &report.stats;
    let rows = [
        (
            "Clock",
            if paused { "Stopped" } else { "Running" }.to_owned(),
        ),
        ("Tick", group_thousands(&report.tick.to_string())),
        ("Gravity", format!("{gravity} m/s²")),
        (
            "Health",
            format!(
                "{} HP",
                report
                    .survival
                    .map_or(report.sandbox_body.health, |s| s.vitals.health)
            ),
        ),
        (
            "Body temperature",
            format!(
                "{:.2} K",
                report
                    .survival
                    .map_or(report.sandbox_body.temperature_k, |s| s
                        .vitals
                        .temperature_k)
            ),
        ),
        ("Target Ticks per second", report.target_rate.to_string()),
        ("Ticks per second", format!("{ticks_per_second:.1}")),
        (
            "Last Tick took",
            format!("{:.1} ms", report.tick_duration.as_secs_f64() * 1_000.0),
        ),
        ("Total Mass", format_kilograms(stats.total_mass_grams)),
        (
            "Lost to space",
            format_kilograms(stats.mass_lost_to_space_grams),
        ),
        ("Active Chunks", stats.active_chunks.to_string()),
        ("Settled Chunks", stats.settled_chunks.to_string()),
        ("Dormant Chunks", stats.dormant_chunks.to_string()),
    ];
    egui::Grid::new("simulation stats")
        .num_columns(2)
        .show(ui, |ui| {
            for (name, value) in rows {
                ui.label(name);
                ui.label(value);
                ui.end_row();
            }
        });
}

/// `grams` in kilograms, to the gram, so a change of a single gram shows: "1,234.567 kg".
fn format_kilograms(grams: u64) -> String {
    let whole = group_thousands(&(grams / 1_000).to_string());
    format!("{whole}.{:03} kg", grams % 1_000)
}

/// The Debug Console, which the console key opens and closes while the World runs. It keeps its
/// log and history for the app run.
#[derive(Resource, Default)]
struct Console {
    state: console::ConsoleState,
    /// The worker's answers still to come, in the order their commands were sent.
    replies: VecDeque<crossbeam_channel::Receiver<String>>,
    /// Whether the console was open last frame: its line takes focus as it opens.
    opened: bool,
}

impl Console {
    /// Prints each answer that has come, in the order the commands were sent, so a second
    /// command never hides the first one's answer.
    fn print_replies(&mut self) {
        while let Some(reply) = self.replies.front() {
            match reply.try_recv() {
                Ok(text) => self.state.print(console::LineKind::Reply, text),
                Err(crossbeam_channel::TryRecvError::Empty) => break,
                // The World closed before the worker answered.
                Err(crossbeam_channel::TryRecvError::Disconnected) => {}
            }
            self.replies.pop_front();
        }
    }
}

/// Draws the console while it is open: a movable, resizable window with the log above the line.
/// egui remembers where the player moved it and how large they made it while the World is open:
/// each World's camera brings a new egui context.
fn draw_console(
    mut contexts: EguiContexts,
    mut console: ResMut<Console>,
    mut gravity: ResMut<Gravity>,
    mut fluids: ResMut<FluidEffects>,
    mut clock: Clock,
    policy: Res<InputPolicy>,
) -> Result {
    console.print_replies();
    if policy.panel != Some(InputPanel::Console) {
        console.opened = false;
        return Ok(());
    }
    let console = &mut *console;
    let ctx = contexts.ctx_mut()?;
    let screen = ctx.viewport_rect();
    egui::Window::new("Debug Console")
        .default_rect(egui::Rect::from_min_size(
            screen.min + screen.size() * 0.05,
            screen.size() * egui::vec2(0.6, 0.5),
        ))
        .min_size([320., 180.])
        .resizable(true)
        .collapsible(false)
        .show(ctx, |ui| {
            let submitted = egui::Panel::bottom(egui::Id::new("debug console input"))
                .frame(egui::Frame::NONE)
                .show_separator_line(false)
                .show(ui, |ui| console_input(ui, console))
                .inner;
            if let Some(command) = submitted {
                run(command, console, &mut gravity, &mut fluids, &mut clock);
            }
            egui::CentralPanel::no_frame().show(ui, |ui| console_log(ui, &console.state));
        });
    Ok(())
}

/// The log, scrolled to its newest line unless the player scrolls up: echoed commands in weak
/// ink, replies in ink, errors in red.
fn console_log(ui: &mut egui::Ui, state: &console::ConsoleState) {
    use console::LineKind;
    egui::ScrollArea::vertical()
        .stick_to_bottom(true)
        .auto_shrink(false)
        .show(ui, |ui| {
            for (kind, text) in state.log() {
                let color = match kind {
                    LineKind::Echo => ui.visuals().weak_text_color(),
                    LineKind::Reply => ui.visuals().text_color(),
                    LineKind::Error => ui.visuals().error_fg_color,
                };
                ui.label(egui::RichText::new(text).monospace().color(color));
            }
        });
}

/// The line and its Submit button, and the suggestions under the line while it has focus. Up
/// and Down walk the history, and Tab completes. Returns what Enter or Submit submitted.
fn console_input(
    ui: &mut egui::Ui,
    console: &mut Console,
) -> Option<Result<console::Command, String>> {
    let id = egui::Id::new("debug console line");
    let state = &mut console.state;
    let focused = ui.memory(|memory| memory.has_focus(id));
    if focused {
        // Taken before the line is drawn, so egui doesn't also move its text cursor.
        let pressed = |key| ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
        let before = state.line.clone();
        if pressed(egui::Key::ArrowUp) {
            state.recall_older();
        }
        if pressed(egui::Key::ArrowDown) {
            state.recall_newer();
        }
        if pressed(egui::Key::Tab) {
            state.complete();
        }
        if state.line != before {
            cursor_to_end(ui.ctx(), id, &state.line);
        }
    }
    ui.add_space(4.);
    let (field, clicked) = ui
        .horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let clicked = ui.button("Submit").clicked();
                let field = egui::TextEdit::singleline(&mut state.line)
                    .id(id)
                    .font(egui::TextStyle::Monospace)
                    .hint_text("help lists the commands")
                    .desired_width(f32::INFINITY)
                    // Tab completes rather than moving focus to the button.
                    .lock_focus(true);
                (ui.add(field), clicked)
            })
            .inner
        })
        .inner;
    if !console.opened {
        field.request_focus();
        console.opened = true;
    }
    let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    let submitted = if entered || clicked {
        field.request_focus();
        state.submit()
    } else {
        None
    };
    // A click on a suggestion takes focus from the line before the list is drawn, so the list
    // shows on that frame too.
    let suggestions = state.suggestions();
    if (focused || field.has_focus()) && !suggestions.is_empty() {
        let mut chosen = None;
        egui::Area::new(id.with("suggestions"))
            .order(egui::Order::Foreground)
            .fixed_pos(field.rect.left_bottom() + egui::vec2(0., 2.))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    for command in suggestions {
                        let text = egui::RichText::new(command.described()).monospace();
                        let button = egui::Button::new(text)
                            .frame(false)
                            .wrap_mode(egui::TextWrapMode::Extend);
                        if ui.add(button).clicked() {
                            chosen = Some(command);
                        }
                    }
                });
            });
        if let Some(command) = chosen {
            state.choose(command);
            cursor_to_end(ui.ctx(), id, &state.line);
            field.request_focus();
        }
    }
    submitted
}

/// Puts the text cursor of the line `id` after its last character, once the line has changed
/// under it.
fn cursor_to_end(ctx: &egui::Context, id: egui::Id, line: &str) {
    if let Some(mut text) = egui::TextEdit::load_state(ctx, id) {
        let end = egui::text::CCursor::new(line.chars().count());
        text.cursor
            .set_char_range(Some(egui::text::CCursorRange::one(end)));
        text.store(ctx, id);
    }
}

/// Runs a submitted command, printing what it says to the log. A command for the worker prints
/// its answer once it comes.
fn run(
    command: Result<console::Command, String>,
    console: &mut Console,
    gravity: &mut Gravity,
    fluids: &mut FluidEffects,
    clock: &mut Clock,
) {
    use console::{Command, FluidControl, LineKind, WorkerControl};
    let state = &mut console.state;
    let control = match command {
        Err(error) => return state.print(LineKind::Error, error),
        Ok(Command::Help) => {
            let usages: Vec<_> = console::COMMANDS.iter().map(|c| c.usage).collect();
            state.print(LineKind::Reply, usages.join(" · "));
            state.print(
                LineKind::Reply,
                "cmdlist says what each one does, and find TEXT searches them",
            );
            return;
        }
        Ok(Command::List(filter)) => {
            let mut found = false;
            for command in console::matching(filter.as_deref()) {
                found = true;
                state.print(LineKind::Reply, command.described());
            }
            if !found {
                state.print(
                    LineKind::Reply,
                    format!("No command matches \"{}\"", filter.unwrap_or_default()),
                );
            }
            return;
        }
        Ok(Command::Clear) => return state.clear(),
        Ok(Command::Gravity(value)) => {
            if let Some(g) = value {
                gravity.0 = g;
            }
            return state.print(LineKind::Reply, format!("{} m/s²", gravity.0));
        }
        Ok(Command::Fluid(FluidControl::Glide(value))) => {
            if let Some(on) = value {
                fluids.glide = on;
            }
            return state.print(LineKind::Reply, format!("glide {}", u8::from(fluids.glide)));
        }
        Ok(Command::Fluid(FluidControl::Rain(value))) => {
            if let Some(on) = value {
                fluids.rain = on;
            }
            return state.print(LineKind::Reply, format!("rain {}", u8::from(fluids.rain)));
        }
        Ok(Command::Fluid(FluidControl::Slopes(value))) => {
            if let Some(on) = value {
                fluids.slopes = on;
            }
            return state.print(
                LineKind::Reply,
                format!("slopes {}", u8::from(fluids.slopes)),
            );
        }
        Ok(Command::Fluid(FluidControl::Swirls(value))) => {
            if let Some(on) = value {
                fluids.swirls = on;
            }
            return state.print(
                LineKind::Reply,
                format!("swirls {}", u8::from(fluids.swirls)),
            );
        }
        Ok(Command::Fluid(FluidControl::Clouds(value))) => {
            if let Some(on) = value {
                fluids.clouds = on;
            }
            return state.print(
                LineKind::Reply,
                format!("clouds {}", u8::from(fluids.clouds)),
            );
        }
        Ok(Command::Fluid(FluidControl::CloudDistance(value))) => {
            if let Some(metres) = value {
                fluids.cloud_distance = metres;
            }
            return state.print(
                LineKind::Reply,
                format!("cloud_distance {} m", fluids.cloud_distance),
            );
        }
        Ok(Command::Fluid(FluidControl::Fog(value))) => {
            if let Some(on) = value {
                fluids.fog = on;
            }
            return state.print(LineKind::Reply, format!("fog {}", u8::from(fluids.fog)));
        }
        Ok(Command::Worker(control)) => control,
        Ok(clock_command @ (Command::Pause | Command::Resume | Command::Step)) => {
            let action = match clock_command {
                Command::Pause => ClockAction::Pause,
                Command::Resume => ClockAction::Resume,
                _ if clock.paused() => ClockAction::Step,
                _ => return state.print(LineKind::Error, "Pause the clock before stepping"),
            };
            clock.apply(action);
            WorkerControl::Status
        }
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    clock.bridge.send(SimCommand::Console(control, Some(tx)));
    console.replies.push_back(rx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mass_is_shown_in_kilograms_to_the_gram() {
        assert_eq!(format_kilograms(0), "0.000 kg");
        // 1,430 g = 1.43 kg: a full Cell of Oxygen.
        assert_eq!(format_kilograms(1_430), "1.430 kg");
        // 2,831,155,200,123 g ≈ 1,000,000 full Cells of Granite, plus 123 g.
        assert_eq!(format_kilograms(2_831_155_200_123), "2,831,155,200.123 kg");
    }
}
