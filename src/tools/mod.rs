//! Shared hotbar selection and Sandbox edits. Survival actions use carried Mass on the simulation thread.

mod brush;
mod palette;
mod slots;
mod survival;
mod target;
use crate::saves::GameMode;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;
use bevy_egui::{EguiPrimaryContextPass, egui};
use sim::{Cell, CellPos, Edit, ElementId, Phase};

use crate::input_policy::{InputPolicy, gameplay_input};
use crate::player::raycast::{Hit, REACH, raycast};
use crate::player::{AwaitingSpawn, Player, PlayerSystems};
use crate::session::{Play, Session, SessionSystems};
use crate::settings::{Action, ActionInput, Settings};
use crate::sim_bridge::{Elements, SimBridge, SimCommand, SimReport};
use crate::world::WorldView;
use brush::{BrushStroke, brush_cells};
pub use palette::{Palette, Tool, cell_of, full_mass_grams, tool_hint};
pub use target::{placement_target, stops_sight};

/// How many Ticks the log follows the Cell an Edit changed: 5 s.
const WATCH_TICKS: u64 = 25;

/// The colour the Cell a tool would change is outlined in.
const OUTLINE_COLOR: Color = Color::WHITE;

/// The god tools and their palette, while a World is open. Needs the session, the input policy,
/// the sim bridge and the player, and `EguiPlugin`.
pub struct GodToolsPlugin;

impl Plugin for GodToolsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<survival::DigInput>()
            .init_resource::<survival::HeldStack>()
            .add_systems(OnExit(Play::Running), survival::reset_input)
            .add_systems(
                Last,
                survival::input
                    .run_if(in_state(Play::Running))
                    .run_if(resource_exists_and_equals(GameMode::Survival)),
            );
        app.init_resource::<ActionFeedback>()
            .init_resource::<Aim>()
            .init_resource::<WatchedCell>()
            .init_resource::<Settings>()
            .add_systems(
                OnEnter(Session::Open),
                set_up_tools.in_set(SessionSystems::Build),
            )
            // The tools act before the player's systems, on the Cell in view as it was at the end
            // of the last frame: what the player saw when they clicked.
            .add_systems(
                Update,
                (
                    choose_slot.run_if(gameplay_input),
                    action_feedback,
                    use_tool.run_if(resource_exists_and_equals(GameMode::Sandbox)),
                )
                    .chain()
                    .before(PlayerSystems)
                    .run_if(in_state(Session::Open)),
            )
            .add_systems(
                Update,
                (aim, outline_target, log_watched_cell)
                    .chain()
                    .after(PlayerSystems)
                    .run_if(in_state(Session::Open)),
            )
            .add_systems(
                EguiPrimaryContextPass,
                (
                    palette::draw_palette.run_if(resource_exists_and_equals(GameMode::Sandbox)),
                    survival::inventory_window
                        .run_if(resource_exists_and_equals(GameMode::Survival)),
                )
                    .run_if(in_state(Session::Open)),
            );
    }
}

/// Show a passive hotbar during play and a closable editor while inventory owns input.
fn hotbar_window(
    ctx: &egui::Context,
    title: &str,
    policy: &mut InputPolicy,
    draw: impl FnOnce(&mut egui::Ui, bool),
) {
    let editing = policy.panel == Some(crate::input_policy::InputPanel::Inventory);
    let mut open = true;
    let window = if editing {
        egui::Window::new(title)
            .default_height((ctx.viewport_rect().height() - 48.).min(388.))
            .max_height(ctx.viewport_rect().height() - 40.)
            .vscroll(ctx.viewport_rect().height() < 500.)
            .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
            .open(&mut open)
    } else {
        egui::Window::new("Hotbar")
            .title_bar(false)
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -8.0])
            .interactable(false)
    };
    window
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| draw(ui, editing));
    if !open {
        policy.panel = None;
    }
}

/// The Cell in view: the first Cell within reach of the player's eyes, along their line of sight,
/// that is neither Vacuum nor gas. Dig and the heat brush act on it, and Place puts
/// down against it. `None` while nothing is in reach, or the player is waiting to spawn.
///
/// It is found once the player has moved for the frame, so during `Update` before
/// [`PlayerSystems`] it is the Cell in view on the last frame drawn.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Deref)]
pub struct Aim(pub Option<Hit>);

/// A short-lived explanation beside the crosshair for client-side targeting failures.
#[derive(Resource, Default)]
pub(crate) struct ActionFeedback {
    pub message: Option<&'static str>,
    expires: f64,
}

fn action_feedback(
    buttons: ToolButtons,
    aim: Res<Aim>,
    cells: Cells,
    time: Res<Time>,
    mut feedback: ResMut<ActionFeedback>,
    mode: Res<GameMode>,
) {
    let now = time.elapsed_secs_f64();
    let dig = buttons.just_pressed(Action::Dig);
    let place = buttons.just_pressed(Action::Place);
    if !(dig || place) {
        if now >= feedback.expires {
            feedback.message = None;
        }
        return;
    }
    feedback.message = match **aim {
        None => Some("No target within reach"),
        Some(hit) if dig && cells.is_floor(cell_pos(hit.cell)) => {
            Some("The Planet floor cannot be dug")
        }
        Some(hit) if place && *mode == GameMode::Sandbox => match cells.placement_target(hit) {
            None => Some("Aim at an exposed face"),
            Some(pos) if cells.is_floor(cell_pos(pos)) => {
                Some("The Planet floor cannot be changed")
            }
            _ => None,
        },
        _ => None,
    };
    feedback.expires = now + 2.0;
}

/// The Cell the latest Edit changed, which the log follows for [`WATCH_TICKS`].
#[derive(Resource, Clone, Copy, Debug, Default)]
struct WatchedCell {
    pos: Option<CellPos>,
    /// The last Tick to log it after.
    until_tick: u64,
    /// The Cell as last logged.
    logged: Option<Cell>,
}

/// The Cells as the game last heard them from the simulation.
#[derive(SystemParam)]
struct Cells<'w> {
    view: Res<'w, WorldView>,
    elements: Res<'w, Elements>,
}

impl Cells<'_> {
    /// The Cell at `cell`, or `None` if its Chunk isn't in the view.
    fn get(&self, cell: IVec3) -> Option<Cell> {
        self.view.cell(cell_pos(cell))
    }

    /// The Phase of the Cell at `cell`, or `None` if its Chunk isn't in the view.
    fn phase_at(&self, cell: IVec3) -> Option<Phase> {
        self.get(cell)
            .map(|cell| self.elements.get(cell.element).phase)
    }

    /// The Cell the tool puts down against `hit`, if it can: see [`placement_target`].
    fn placement_target(&self, hit: Hit) -> Option<IVec3> {
        placement_target(hit, |cell| self.phase_at(cell))
    }

    /// Whether `pos` lies in a Planet's floor, which takes no Edit.
    fn is_floor(&self, pos: CellPos) -> bool {
        self.view.bounds().floor_y() == Some(pos.y)
    }

    /// `cell`'s Element, Mass and temperature, for the log.
    fn describe(&self, cell: Cell) -> String {
        let name = &self.elements.get(cell.element).name;
        if cell.element == ElementId::VACUUM {
            return name.clone();
        }
        let kg = f64::from(cell.mass_grams) / 1_000.0;
        let celsius = cell.temperature_k - 273.15;
        format!("{name}, {kg:.3} kg at {celsius:.2} °C")
    }
}

/// The tools' actions, as far as the tools may use them: only while input is gameplay input, and
/// egui doesn't want the pointer.
#[derive(SystemParam)]
struct ToolButtons<'w> {
    actions: ActionInput<'w>,
    policy: Res<'w, InputPolicy>,
    ui: Res<'w, EguiWantsInput>,
}

impl ToolButtons<'_> {
    fn usable(&self) -> bool {
        self.policy.gameplay && !self.ui.wants_any_pointer_input()
    }

    fn just_pressed(&self, action: Action) -> bool {
        self.usable() && self.actions.just_pressed(action)
    }

    fn pressed(&self, action: Action) -> bool {
        self.usable() && self.actions.pressed(action)
    }
}

/// Sends Edits to the simulation, and has the log follow the Cells they change.
#[derive(SystemParam)]
struct Editor<'w> {
    bridge: Res<'w, SimBridge>,
    report: Res<'w, SimReport>,
    watched: ResMut<'w, WatchedCell>,
}

impl Editor<'_> {
    fn send(&self, edit: Edit) {
        self.bridge.send(SimCommand::Edit(edit));
    }

    /// Has the log follow `pos`, which held `old` before the Edit, for the next [`WATCH_TICKS`].
    /// Until the Edit's result reaches the game, the Cell still reads as `old`, which isn't
    /// logged. While the log is following `pos` already, it carries on from where it was.
    fn watch(&mut self, pos: CellPos, old: Option<Cell>) {
        let until_tick = self.report.tick + WATCH_TICKS;
        if self.watched.pos == Some(pos) {
            self.watched.until_tick = until_tick;
            return;
        }
        *self.watched = WatchedCell {
            pos: Some(pos),
            until_tick,
            logged: old,
        };
    }
}

/// Starts a World's tools afresh: the palette set for its Elements, nothing in view
/// and nothing followed in the log.
fn set_up_tools(
    mut commands: Commands,
    elements: Res<Elements>,
    mut aim: ResMut<Aim>,
    mut watched: ResMut<WatchedCell>,
) {
    commands.insert_resource(ActionFeedback::default());
    commands.insert_resource(Palette::new(&elements));
    *aim = Aim::default();
    *watched = WatchedCell::default();
}

fn choose_slot(
    actions: ActionInput,
    mut palette: ResMut<Palette>,
    mode: Res<GameMode>,
    bridge: Res<SimBridge>,
    report: Res<SimReport>,
) {
    let Some(index) = Action::HOTBAR
        .iter()
        .position(|action| actions.just_pressed(*action))
    else {
        return;
    };
    match *mode {
        GameMode::Sandbox => palette.selected = index,
        GameMode::Survival => {
            if let Some(state) = report.survival {
                bridge.send(SimCommand::SelectHotbar {
                    life: state.life,
                    selected: index as u8,
                });
            }
        }
    }
}

/// Finds the Cell in view.
fn aim(
    eyes: Single<&Transform, (With<Player>, Without<AwaitingSpawn>)>,
    cells: Cells,
    mode: Res<GameMode>,
    mut aim: ResMut<Aim>,
) {
    let hit = raycast(eyes.translation, *eyes.forward(), REACH, |cell| {
        cells.phase_at(cell).is_some_and(|phase| {
            if *mode == GameMode::Survival {
                phase == Phase::Solid
            } else {
                stops_sight(phase)
            }
        })
    });
    aim.set_if_neq(Aim(hit));
}

/// Applies the Sandbox actions pressed this frame. A heat brush stroke ends as soon as its input is
/// up, or the tools can't use it, before it heats any more.
fn use_tool(
    buttons: ToolButtons,
    time: Res<Time>,
    aim: Res<Aim>,
    palette: Res<Palette>,
    cells: Cells,
    mut editor: Editor,
    mut stroke: Local<BrushStroke>,
) {
    if buttons.just_pressed(Action::Dig)
        && let Some(hit) = **aim
        && let Some(old) = cells.get(hit.cell)
        && !cells.is_floor(cell_pos(hit.cell))
    {
        let pos = cell_pos(hit.cell);
        info!("dug out {} at {}", cells.describe(old), show(pos));
        editor.send(Edit::Dig { pos });
        editor.watch(pos, Some(old));
    }
    if buttons.just_pressed(Action::Place)
        && let Some(target) = aim.and_then(|hit| cells.placement_target(hit))
        && !cells.is_floor(cell_pos(target))
    {
        let cell = palette.slots[palette.selected];
        let pos = cell_pos(target);
        info!("placed {} at {}", cells.describe(cell), show(pos));
        editor.send(Edit::Place { pos, cell });
        editor.watch(pos, cells.get(target));
    }
    if !buttons.pressed(Action::HeatBrush) {
        stroke.end();
        return;
    }
    if buttons.just_pressed(Action::HeatBrush) {
        stroke.start();
    }
    if let Some(seconds) = stroke.hold(time.delta_secs())
        && let Some(hit) = **aim
    {
        let kelvin = palette.brush_strength * seconds;
        let mut shifted = 0;
        for cell in brush_cells(hit.cell, palette.brush_radius) {
            if cells
                .get(cell)
                .is_some_and(|c| c.element != ElementId::VACUUM)
                && !cells.is_floor(cell_pos(cell))
            {
                editor.send(Edit::ShiftTemperature {
                    pos: cell_pos(cell),
                    kelvin,
                });
                shifted += 1;
            }
        }
        let centre = cell_pos(hit.cell);
        debug!(
            "the heat brush shifted {shifted} Cells around {} by {kelvin:+.2} K",
            show(centre)
        );
        editor.watch(centre, cells.get(hit.cell));
    }
}

/// Outlines the targeted Cell. While the Heat Brush is held, it also shows how far the
/// brush reaches.
fn outline_target(
    aim: Res<Aim>,
    palette: Res<Palette>,
    buttons: ToolButtons,
    mode: Res<GameMode>,
    mut gizmos: Gizmos,
) {
    let Some(hit) = **aim else {
        return;
    };
    let target = hit.cell;
    let centre = target.as_vec3() + Vec3::splat(0.5);
    // A little larger than the Cell, so its faces don't hide the outline.
    let outline = Transform::from_translation(centre).with_scale(Vec3::splat(1.02));
    gizmos.cube(outline, OUTLINE_COLOR);
    if *mode == GameMode::Sandbox
        && buttons.pressed(Action::HeatBrush)
        && palette.brush_radius > 0.0
    {
        gizmos.sphere(
            Isometry3d::from_translation(centre),
            palette.brush_radius,
            OUTLINE_COLOR,
        );
    }
}

/// After each Tick, logs the Cell the latest Edit changed if it has changed since it was last
/// logged, for [`WATCH_TICKS`] after that Edit.
fn log_watched_cell(report: Res<SimReport>, cells: Cells, mut watched: ResMut<WatchedCell>) {
    if !report.is_changed() {
        return;
    }
    let Some(pos) = watched.pos else {
        return;
    };
    if report.tick > watched.until_tick {
        watched.pos = None;
        return;
    }
    let Some(cell) = cells.view.cell(pos) else {
        return;
    };
    if watched.logged != Some(cell) {
        info!(
            "Tick {}: {} holds {}",
            report.tick,
            show(pos),
            cells.describe(cell)
        );
        watched.logged = Some(cell);
    }
}

fn cell_pos(cell: IVec3) -> CellPos {
    CellPos::new(cell.x, cell.y, cell.z)
}

/// `pos` as `(x, y, z)`, for the log.
fn show(pos: CellPos) -> String {
    format!("({}, {}, {})", pos.x, pos.y, pos.z)
}
