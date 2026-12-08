//! The Field Atlas palette is shared by every panel associated with a camera, and so is the
//! interface scale.
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::{EguiContext, egui};
use egui::Color32;

use crate::settings::Settings;

pub(super) fn style(mut contexts: Query<&mut EguiContext, Added<EguiContext>>) {
    for mut context in &mut contexts {
        let ctx = context.get_mut();
        // The interface scale setting is the only thing that zooms the interface.
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        let mut fonts = egui::FontDefinitions::default();
        let name = "Field Atlas heading";
        let family = egui::FontFamily::Name(name.into());
        fonts.font_data.insert(
            name.into(),
            egui::FontData::from_static(include_bytes!(
                "../../assets/fonts/LiberationSerif-Bold.ttf"
            ))
            .into(),
        );
        fonts.families.insert(family.clone(), vec![name.into()]);
        // Every monospace text, the Debug Console's included, is Liberation Mono. egui's own
        // monospace fonts stay behind it for any character it lacks.
        let mono = "Liberation Mono";
        fonts.font_data.insert(
            mono.into(),
            egui::FontData::from_static(include_bytes!(
                "../../assets/fonts/LiberationMono-Regular.ttf"
            ))
            .into(),
        );
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, mono.into());
        ctx.set_fonts(fonts);
        ctx.all_styles_mut(|style| {
            style.text_styles.insert(
                egui::TextStyle::Heading,
                egui::FontId::new(23., family.clone()),
            );
            style.text_styles.insert(
                egui::TextStyle::Monospace,
                egui::FontId::new(14., egui::FontFamily::Monospace),
            );
        });
        let mut visuals = egui::Visuals::light();
        let ink = Color32::from_rgb(37, 57, 44);
        let paper = Color32::from_rgb(235, 232, 212);
        let moss = Color32::from_rgb(188, 207, 151);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(220, 223, 199);
        visuals.window_fill = paper;
        visuals.panel_fill = paper;
        visuals.window_stroke = egui::Stroke::new(2., ink);
        visuals.window_corner_radius = 3.into();
        visuals.override_text_color = Some(ink);
        visuals.weak_text_color = Some(Color32::from_rgb(75, 87, 68));
        visuals.extreme_bg_color = Color32::from_rgb(249, 247, 230);
        visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(211, 216, 191);
        visuals.widgets.hovered.weak_bg_fill = moss;
        visuals.widgets.active.weak_bg_fill = moss;
        visuals.selection.bg_fill = moss;
        visuals.selection.stroke = egui::Stroke::new(2., ink);
        ctx.set_visuals(visuals);
    }
}

/// Draws every egui context at the applied interface scale for the primary window's size. A
/// change takes effect in egui's next pass.
pub(super) fn apply_interface_scale(
    settings: Res<Settings>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    mut contexts: Query<&mut EguiContext>,
) {
    let Some(window) = window else { return };
    let logical = window.resolution.size();
    // A minimised window has no size to fit the interface to: keep the scale it had.
    if logical.min_element() < 1.0 {
        return;
    }
    let zoom = settings.display.interface_scale.zoom(logical);
    for mut context in &mut contexts {
        let ctx = context.get_mut();
        if ctx.zoom_factor() != zoom {
            ctx.set_zoom_factor(zoom);
        }
    }
}

/// A stepped cross-section of the Planet behind the launch pages.
pub(super) fn landscape(ctx: &egui::Context) {
    let rect = ctx.viewport_rect();
    let p = ctx.layer_painter(egui::LayerId::background());
    let width = rect.width();
    let sun = rect.min + egui::vec2(width * 0.76, rect.height() * 0.22);
    p.circle_filled(sun, rect.height() * 0.044, Color32::from_rgb(250, 238, 195));
    for (depth, color) in [
        [149, 178, 170],
        [102, 140, 126],
        [69, 101, 78],
        [83, 77, 63],
    ]
    .into_iter()
    .enumerate()
    {
        let step = (width / 90.).max(5.);
        let mut x = rect.left();
        while x < rect.right() {
            let t = (x - rect.left()) / width;
            let wave = (t * 8. + depth as f32).sin() * 0.07 + (t * 19.).cos() * 0.022;
            let y = rect.top()
                + ((0.40 + depth as f32 * 0.12 + wave) * rect.height() / step).floor() * step;
            let [r, g, b] = color;
            p.rect_filled(
                egui::Rect::from_min_max(egui::pos2(x, y), egui::pos2(x + step, rect.bottom())),
                0,
                Color32::from_rgb(r, g, b),
            );
            if depth == 3 {
                let column = ((x - rect.left()) / step).round() as i32;
                for layer in 1..4 {
                    let offset = (column * 13 + layer * 7).rem_euclid(19);
                    if offset < 5 {
                        let mark =
                            egui::pos2(x + step * 0.18, y + step * (layer * 2 + offset) as f32);
                        p.rect_filled(
                            egui::Rect::from_min_size(mark, egui::vec2(step * 0.6, step * 0.2)),
                            0,
                            Color32::from_rgb(105, 96, 76),
                        );
                    }
                }
            }
            x += step;
        }
    }
}
