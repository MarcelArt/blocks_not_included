//! The crosshair, and the readout panel in the top-right corner. The panel shows the Cell in view
//! (the Target) and the Cell at the player's eyes (At head), as the game last heard them from the
//! simulation: up to one Tick old (ADR 0003). In Survival it also shows the player's Body: health,
//! temperature, breath, and whatever is costing health.
//!
//! On a Planet whose x and z wrap, each Cell's canonical X and Z show beside its local position,
//! so a seam crossing is easy to see: they jump from 511 to 0 as the local X runs on to 512.

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use sim::{Bounds, Cell, ElementTable, Phase, Physiology, Vitals};

use crate::player::raycast::REACH;
use crate::player::{AwaitingSpawn, Player};
use crate::session::Session;
use crate::settings::Settings;
use crate::sim_bridge::{Elements, SimReport};
use crate::tools::Aim;
use crate::world::WorldView;

/// How far each arm of the crosshair reaches from the centre of the screen, in points.
const CROSSHAIR_ARM: f32 = 6.0;

/// The crosshair and the readout panel, while a World is open. Needs the session, the sim
/// bridge, the player, the god tools (for the Cell in view) and `EguiPlugin`.
pub struct ReadoutPlugin;

impl Plugin for ReadoutPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .add_systems(
                EguiPrimaryContextPass,
                (draw_crosshair, draw_readout).run_if(in_state(Session::Open)),
            );
    }
}

/// Draws a small white cross, outlined in black so it shows against the sky, at the centre of the
/// screen: where the player's line of sight points.
fn draw_crosshair(
    mut contexts: EguiContexts,
    report: Res<SimReport>,
    policy: Res<crate::input_policy::InputPolicy>,
    elements: Res<Elements>,
    feedback: Res<crate::tools::ActionFeedback>,
    palette: Res<crate::tools::Palette>,
) -> Result {
    if !policy.gameplay {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let centre = ctx.viewport_rect().center();
    // Behind egui's windows, in front of the world.
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("crosshair"),
    ));
    let outline = egui::Stroke::new(3.0, egui::Color32::from_black_alpha(160));
    let cross = egui::Stroke::new(1.0, egui::Color32::WHITE);
    for (arm, stroke) in [(CROSSHAIR_ARM + 1.0, outline), (CROSSHAIR_ARM, cross)] {
        let (across, down) = (egui::vec2(arm, 0.0), egui::vec2(0.0, arm));
        painter.line_segment([centre - across, centre + across], stroke);
        painter.line_segment([centre - down, centre + down], stroke);
    }
    let message = if let Some(note) = feedback.message {
        Some(note.to_owned())
    } else if let Some(state) = report.survival {
        let inv = state.inventory;
        let stack = inv.selected_stack();
        if let Some(note) = state.action_note {
            Some(note.to_owned())
        } else if let Some((done, total)) = state.dig_progress {
            Some(format!("Digging  {}%", 100 * done / total.max(1)))
        } else {
            stack.map(|s| {
                format!(
                    "{} · Place {}",
                    elements.get(s.element).name,
                    format_mass(inv.grams)
                )
            })
        }
    } else {
        let cell = palette.slots[palette.selected];
        Some(format!(
            "{} · Place {}",
            elements.get(cell.element).name,
            format_mass(cell.mass_grams)
        ))
    };
    if let Some(message) = message {
        let galley = painter.layout_no_wrap(
            message,
            egui::FontId::proportional(13.),
            egui::Color32::WHITE,
        );
        let pos = centre + egui::vec2(14., 14.);
        painter.rect_filled(
            egui::Rect::from_min_size(pos, galley.size()).expand(4.),
            2,
            egui::Color32::from_rgb(35, 53, 42),
        );
        painter.galley(pos, galley, egui::Color32::WHITE);
    }
    Ok(())
}

/// Draws the readout panel in the top-right corner.
fn draw_readout(
    mut contexts: EguiContexts,
    settings: Res<Settings>,
    policy: Res<crate::input_policy::InputPolicy>,
    diagnostics: Res<DiagnosticsStore>,
    aim: Res<Aim>,
    (view, elements, report): (Res<WorldView>, Res<Elements>, Res<SimReport>),
    eyes: Query<&Transform, (With<Player>, Without<AwaitingSpawn>)>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    if policy.panel.is_some() {
        return Ok(());
    }
    if let Some(state) = report.survival {
        egui::Window::new("Body")
            .anchor(egui::Align2::LEFT_TOP, [8., 8.])
            .title_bar(false)
            .resizable(false)
            .interactable(false)
            .show(ctx, |ui| {
                body_rows(ui, &state.vitals, &Physiology::default())
            });
    }
    egui::Window::new("Readout")
        .anchor(egui::Align2::RIGHT_TOP, [-8.0, 8.0])
        .title_bar(false)
        .resizable(false)
        // It only shows things, so it never takes the pointer.
        .interactable(false)
        .show(ctx, |ui| {
            // Wide enough for most values, so the panel doesn't jitter as they change.
            ui.set_min_width(190.0);
            if settings.display.show_fps
                && let Some(fps) = diagnostics
                    .get(&FrameTimeDiagnosticsPlugin::FPS)
                    .and_then(|d| d.smoothed())
            {
                ui.monospace(format!("{fps:.0} FPS"));
            }
            // Before the layouts split, so both show it.
            if let Some(biome) = report.biome {
                ui.label(format!("Biome · {}", biome.name()));
            }
            if ctx.viewport_rect().height() < 500. && !ctx.input(|i| i.modifiers.alt) {
                let cell = aim.and_then(|hit| view.cell(cell_pos(hit.cell)));
                if let Some(c) = cell {
                    ui.strong(format!("Target · {}", elements.get(c.element).name));
                    ui.label(format!(
                        "{} · {}",
                        format_mass(c.mass_grams),
                        format_temperature(c.temperature_k)
                    ));
                } else {
                    ui.label(format!("No target within {REACH} m"));
                }
                ui.weak("Hold Alt for Cell details");
                return;
            }
            let bounds = view.bounds();
            ui.strong("Target");
            match **aim {
                Some(hit) => {
                    let cell = view.cell(cell_pos(hit.cell));
                    cell_rows(ui, "target", hit.cell, bounds, cell, &elements);
                }
                None => {
                    ui.weak(format!("Nothing solid or liquid within {REACH} m"));
                }
            }

            ui.separator();
            ui.strong("At head");
            match eyes.single() {
                Ok(eyes) => {
                    let pos = eyes.translation.floor().as_ivec3();
                    let cell = view.cell(cell_pos(pos));
                    cell_rows(ui, "at head", pos, bounds, cell, &elements);
                }
                Err(_) => {
                    ui.weak("Waiting to spawn");
                }
            }
        });
    Ok(())
}

/// Rows of a Survival body's health, temperature and breath, and what is costing it health.
fn body_rows(ui: &mut egui::Ui, vitals: &Vitals, rules: &Physiology) {
    egui::Grid::new("body").num_columns(2).show(ui, |ui| {
        ui.label("Health");
        ui.label(format!("{} / {}", vitals.health, rules.max_health));
        ui.end_row();
        ui.label("Temperature");
        ui.label(format_temperature(vitals.temperature_k));
        ui.end_row();
        ui.label("Breath");
        ui.label(breath_text(vitals, rules));
        ui.end_row();
        ui.label("Harm");
        let harm = harm_text(vitals, rules);
        if harm == "None" {
            ui.label(harm);
        } else {
            ui.colored_label(
                egui::Color32::from_rgb(149, 44, 28),
                egui::RichText::new(harm).strong(),
            );
        }
        ui.end_row();
    });
}

/// How the body's breathing goes: a breath held because the exhale is blocked, the breath held
/// once a due breath was missed (the head is out of Oxygen), or how long since the last breath. A
/// Tick is 0.2 s.
fn breath_text(vitals: &Vitals, rules: &Physiology) -> String {
    let seconds = vitals.ticks_without_breath as f32 * 0.2;
    if vitals.pending_exhale_grams > 0 {
        format!("Exhale blocked ({} g held)", vitals.pending_exhale_grams)
    } else if vitals.ticks_without_breath >= rules.breath_interval_ticks {
        format!("Holding breath · {seconds:.1} s")
    } else {
        format!("{seconds:.1} s since last")
    }
}

/// What is costing the body health, one point per Tick each, or "None".
fn harm_text(vitals: &Vitals, rules: &Physiology) -> String {
    let hazards = vitals.hazards(rules);
    let names: Vec<&str> = [
        (hazards.suffocating, "No Oxygen"),
        (hazards.too_cold, "Too cold"),
        (hazards.too_hot, "Too hot"),
    ]
    .into_iter()
    .filter_map(|(active, name)| active.then_some(name))
    .collect();
    if names.is_empty() {
        "None".to_owned()
    } else {
        names.join(", ")
    }
}

/// Rows naming the Cell at `pos`, its canonical X and Z in a world of `bounds` that wraps, `cell`
/// as the world view holds it, and its Element, Phase, Mass and temperature. A gas's Mass is its
/// pressure. Vacuum has neither Mass nor temperature.
fn cell_rows(
    ui: &mut egui::Ui,
    id: &str,
    pos: IVec3,
    bounds: Bounds,
    cell: Option<Cell>,
    elements: &ElementTable,
) {
    egui::Grid::new(id).num_columns(2).show(ui, |ui| {
        ui.weak("Cell");
        ui.weak(format!("({}, {}, {})", pos.x, pos.y, pos.z));
        ui.end_row();
        if let Some(canonical) = canonical_x_z(bounds, pos) {
            ui.label("Canonical X/Z");
            ui.label(canonical);
            ui.end_row();
        }
        let Some(cell) = cell else {
            ui.label("Not loaded");
            ui.end_row();
            return;
        };
        let element = elements.get(cell.element);
        ui.label("Element");
        ui.label(&element.name);
        ui.end_row();
        ui.label("Phase");
        ui.label(phase_name(element.phase));
        ui.end_row();
        if element.phase == Phase::Vacuum {
            return;
        }
        ui.label(if element.phase == Phase::Gas {
            "Mass (pressure)"
        } else {
            "Mass"
        });
        ui.label(format_mass(cell.mass_grams));
        ui.end_row();
        ui.label("Temperature");
        ui.label(format_temperature(cell.temperature_k));
        ui.end_row();
    });
}

fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Solid => "Solid",
        Phase::Liquid => "Liquid",
        Phase::Gas => "Gas",
        Phase::Vacuum => "Vacuum",
    }
}

fn cell_pos(cell: IVec3) -> sim::CellPos {
    sim::CellPos::new(cell.x, cell.y, cell.z)
}

/// The canonical X and Z of the Cell at `pos`, as "X, Z", in a world of `bounds` that wraps.
/// `None` in a world without end, where every position is its own.
pub fn canonical_x_z(bounds: Bounds, pos: IVec3) -> Option<String> {
    bounds.is_wrapped().then(|| {
        let canonical = bounds.canonical_cell(cell_pos(pos));
        format!("{}, {}", canonical.x, canonical.z)
    })
}

/// `temperature_k` for the readout, in degrees Celsius to two decimal places.
pub fn format_temperature(temperature_k: f32) -> String {
    let celsius = temperature_k - 273.15;
    // Just below 0 °C would otherwise show as "-0.00 °C".
    let celsius = if celsius.abs() < 0.005 { 0.0 } else { celsius };
    format!("{celsius:.2} °C")
}

/// `grams` for the readout, in the unit its size calls for: whole grams below 1 kg, kilograms up
/// to 1,000 kg (a full Cell of Water), and tonnes above that.
pub fn format_mass(grams: u32) -> String {
    if grams < 1_000 {
        return format!("{grams} g");
    }
    let (amount, unit) = if grams <= 1_000_000 {
        (f64::from(grams) / 1e3, "kg")
    } else {
        (f64::from(grams) / 1e6, "t")
    };
    format!("{} {unit}", three_significant_digits(amount))
}

/// `amount`, at least 1, to three significant digits without trailing zeros, and with commas
/// between thousands from 1,000 on.
fn three_significant_digits(amount: f64) -> String {
    let decimals = if amount < 10.0 {
        2
    } else if amount < 100.0 {
        1
    } else {
        0
    };
    // Rounding may carry into another digit, as 9.996 does to "10.00"; trimming tidies that up.
    let rounded = format!("{amount:.decimals$}");
    let rounded = if rounded.contains('.') {
        rounded.trim_end_matches('0').trim_end_matches('.')
    } else {
        &rounded
    };
    let (whole, fraction) = rounded.split_at(rounded.find('.').unwrap_or(rounded.len()));
    group_thousands(whole) + fraction
}

/// The whole number written in `digits`, with commas between thousands: "1,234,567".
pub(crate) fn group_thousands(digits: &str) -> String {
    let mut grouped = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mass_is_shown_in_the_unit_its_size_calls_for() {
        assert_eq!(format_mass(12), "12 g");
        // 1,430 g = 1.43 kg: a full Cell of Oxygen.
        assert_eq!(format_mass(1_430), "1.43 kg");
        // 1,000,000 g = 1,000 kg: a full Cell of Water stays in kilograms.
        assert_eq!(format_mass(1_000_000), "1,000 kg");
        // 2,700,000 g = 2.7 t: a full Cell of Granite.
        assert_eq!(format_mass(2_700_000), "2.7 t");
    }

    #[test]
    fn mass_shows_three_significant_digits_at_most_without_trailing_zeros() {
        assert_eq!(format_mass(0), "0 g");
        assert_eq!(format_mass(999), "999 g");
        assert_eq!(format_mass(1_000), "1 kg");
        // 12.345 kg and 123.456 kg, to three significant digits.
        assert_eq!(format_mass(12_345), "12.3 kg");
        assert_eq!(format_mass(123_456), "123 kg");
        // 999.999 kg rounds up to 1,000 kg, which is still kilograms.
        assert_eq!(format_mass(999_999), "1,000 kg");
        // 1,000.001 kg is just over 1 t.
        assert_eq!(format_mass(1_000_001), "1 t");
        // The most a Cell can hold: 4,294,967,295 g ≈ 4,295 t.
        assert_eq!(format_mass(u32::MAX), "4,295 t");
    }

    #[test]
    fn a_wrapped_planet_shows_each_cells_canonical_x_and_z() {
        // 512 Cells around: local −1 is 511, and 512 is 0 again, at the corner too.
        let planet = Bounds::wrapped(16, 16);
        assert_eq!(
            canonical_x_z(planet, IVec3::new(-1, 4, 512)),
            Some("511, 0".to_owned())
        );
        assert_eq!(
            canonical_x_z(planet, IVec3::new(600, -9, 3)),
            Some("88, 3".to_owned())
        );
        // Without end, there is nothing more to show.
        assert_eq!(
            canonical_x_z(Bounds::INFINITE, IVec3::new(-1, 4, 512)),
            None
        );
    }

    #[test]
    fn the_body_shows_what_costs_it_health_and_a_held_breath() {
        let rules = Physiology::default();
        let mut vitals = Vitals::new(&rules);
        assert_eq!(harm_text(&vitals, &rules), "None");
        assert_eq!(breath_text(&vitals, &rules), "0.0 s since last");
        vitals.ticks_without_breath = 3;
        assert_eq!(breath_text(&vitals, &rules), "0.6 s since last"); // 3 × 0.2 s.
        // A breath falls due every 10 Ticks, so by 21 one was missed.
        vitals.ticks_without_breath = 21;
        assert_eq!(breath_text(&vitals, &rules), "Holding breath · 4.2 s"); // 21 × 0.2 s.
        vitals.ticks_without_breath = 51;
        vitals.temperature_k = 307.9;
        assert_eq!(harm_text(&vitals, &rules), "No Oxygen, Too cold");
        assert_eq!(breath_text(&vitals, &rules), "Holding breath · 10.2 s");
        vitals.pending_exhale_grams = 2;
        assert_eq!(breath_text(&vitals, &rules), "Exhale blocked (2 g held)");
    }

    #[test]
    fn temperature_is_shown_in_celsius_to_two_decimal_places() {
        // 293.15 K = 20 °C, and 0 K = −273.15 °C.
        assert_eq!(format_temperature(293.15), "20.00 °C");
        assert_eq!(format_temperature(0.0), "-273.15 °C");
        // 273.149 K is −0.001 °C, which rounds to 0.00 °C, without a minus sign.
        assert_eq!(format_temperature(273.149), "0.00 °C");
    }
}
