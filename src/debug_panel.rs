//! The debug panel in the bottom-left corner, which F3 shows and hides: how the simulation is
//! doing, its clock, and what became of the latest version of each of its data files. A new
//! problem with a file shows the panel.
//!
//! P stops the clock and starts it again, and N runs one Tick while it is stopped. The panel's
//! buttons do the same while Alt holds the cursor free. While the World is paused, the clock
//! can't be changed: it stays as it was, to carry on as before once the World resumes.

pub mod console;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

use crate::input_policy::InputPolicy;
use crate::player::Gravity;
use crate::readout::group_thousands;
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
            // Each World's clock starts running.
            .add_systems(
                OnEnter(Session::Open),
                (|mut clock: ResMut<SimClock>, mut commands: Commands| {
                    *clock = SimClock::default();
                    commands.insert_resource(Console::default());
                })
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

#[derive(Resource, Default)]
struct Console {
    line: String,
    output: String,
    reply: Option<crossbeam_channel::Receiver<String>>,
    opened: bool,
}

fn draw_console(
    mut contexts: EguiContexts,
    mut console: ResMut<Console>,
    mut gravity: ResMut<Gravity>,
    mut clock: Clock,
    policy: Res<InputPolicy>,
) -> Result {
    use console::{Command, WorkerControl};
    if policy.panel != Some(crate::input_policy::InputPanel::Console) {
        console.opened = false;
        return Ok(());
    }
    if let Some(reply) = &console.reply
        && let Ok(value) = reply.try_recv()
    {
        console.output = value;
        console.reply = None;
    }
    let mut submit = false;
    egui::Window::new("Debug Console")
        .anchor(egui::Align2::CENTER_TOP, [0., 12.])
        .max_height(contexts.ctx_mut()?.viewport_rect().height() - 36.)
        .vscroll(true)
        .collapsible(false)
        .show(contexts.ctx_mut()?, |ui| {
            ui.label(console::HELP);
            let field = ui.text_edit_singleline(&mut console.line);
            if !console.opened {
                field.request_focus();
                console.opened = true;
            }
            submit = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if submit {
                field.request_focus();
            }
            ui.label(&console.output);
            ui.weak("Esc closes the console");
        });
    if submit {
        console.reply = None;
        let line = std::mem::take(&mut console.line);
        let control = match console::parse(&line) {
            Err(error) => {
                console.output = format!("Invalid command. {error}");
                return Ok(());
            }
            Ok(Command::Help) => {
                console.output = console::HELP.into();
                return Ok(());
            }
            Ok(Command::Gravity(value)) => {
                if let Some(g) = value {
                    gravity.0 = g;
                }
                console.output = format!("{} m/s²", gravity.0);
                return Ok(());
            }
            Ok(Command::Worker(control)) => control,
            Ok(command) => {
                let action = match command {
                    Command::Pause => ClockAction::Pause,
                    Command::Resume => ClockAction::Resume,
                    Command::Step if clock.paused() => ClockAction::Step,
                    _ => {
                        console.output = "Pause the clock before stepping".into();
                        return Ok(());
                    }
                };
                clock.apply(action);
                WorkerControl::Status
            }
        };
        let (tx, rx) = crossbeam_channel::bounded(1);
        clock.bridge.send(SimCommand::Console(control, Some(tx)));
        console.reply = Some(rx);
        console.output.clear();
    }
    Ok(())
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
