//! Material glyphs used in the inventory, on the cursor and in both hotbars.
use bevy_egui::egui::{self, Color32, Pos2};
use sim::{Cell, Element, ElementTable};

pub(super) fn icon(painter: &egui::Painter, rect: egui::Rect, element: &Element) {
    let rgb = match element.name.as_str() {
        "Granite" => [185, 179, 167],
        "Dirt" => [190, 144, 102],
        "Ice" => [219, 243, 237],
        "Igneous Rock" => [152, 135, 141],
        _ => element.color.map(|c| (c * 255.0) as u8),
    };
    let shade = |factor: f32| {
        let [r, g, b] = rgb.map(|c| (c as f32 * factor) as u8);
        Color32::from_rgb(r, g, b)
    };
    let point = |x: f32, y: f32| rect.min + egui::vec2(x, y) * (rect.width() / 32.0);
    for (corners, light) in [
        ([(3., 10.), (16., 3.), (29., 10.), (16., 17.)], 1.0),
        ([(3., 10.), (16., 17.), (16., 30.), (3., 23.)], 0.77),
        ([(16., 17.), (29., 10.), (29., 23.), (16., 30.)], 0.60),
    ] {
        painter.add(egui::Shape::convex_polygon(
            corners.map(|(x, y)| point(x, y)).to_vec(),
            shade(light),
            egui::Stroke::NONE,
        ));
    }
    let marks: &[(f32, f32, f32, f32)] = match element.name.as_str() {
        "Ice" => &[(6., 14., 14., 25.), (20., 17., 23., 22.)],
        "Dirt" => &[
            (6., 16., 13., 20.),
            (8., 21., 13., 24.),
            (19., 21., 26., 17.),
        ],
        "Granite" => &[
            (7., 17., 10., 18.),
            (10., 23., 13., 24.),
            (20., 21., 24., 19.),
        ],
        "Igneous Rock" => &[
            (6., 17., 9., 21.),
            (9., 21., 12., 20.),
            (12., 20., 14., 24.),
            (21., 21., 25., 17.),
        ],
        _ => &[],
    };
    for &(a, b, c, d) in marks {
        painter.line_segment(
            [point(a, b), point(c, d)],
            egui::Stroke::new(rect.width() / 30., shade(1.0)),
        );
    }
}

pub(super) fn slot(
    ui: &mut egui::Ui,
    cell: Option<Cell>,
    elements: &ElementTable,
    key: Option<(usize, String)>,
    selected: bool,
    size: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::click());
    let focused = response.has_focus() || response.hovered() || selected;
    let border = if focused {
        Color32::from_rgb(52, 83, 53)
    } else {
        Color32::from_rgb(150, 156, 131)
    };
    ui.painter().rect(
        rect,
        1,
        Color32::from_rgb(212, 216, 190),
        egui::Stroke::new(if focused { 2.5 } else { 1.0 }, border),
        egui::StrokeKind::Inside,
    );
    if let Some(cell) = cell {
        icon(ui.painter(), rect.shrink(4.), elements.get(cell.element));
    }
    if let Some((key, _)) = &key {
        ui.painter().text(
            rect.left_bottom() + egui::vec2(3., -1.),
            egui::Align2::LEFT_BOTTOM,
            (key + 1).to_string(),
            egui::FontId::monospace(11.),
            Color32::from_rgb(32, 53, 40),
        );
    }
    let mut label = cell.map_or_else(
        || "Empty".into(),
        |c| format!("{} · {} g", elements.get(c.element).name, c.mass_grams),
    );
    if let Some((_, binding)) = key {
        label.push_str(&format!(" · {binding}"));
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    response.on_hover_text(label)
}

pub(super) fn cursor(ui: &egui::Ui, position: Pos2, element: &Element) {
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("held stack"),
    ));
    icon(
        &painter,
        egui::Rect::from_min_size(position + egui::vec2(5., 5.), egui::Vec2::splat(40.)),
        element,
    );
}
