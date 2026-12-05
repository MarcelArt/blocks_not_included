use super::*;
use crate::sim_bridge::SurvivalAim;
use bevy_egui::{EguiContexts, egui};

#[derive(Resource, Default)]
pub(super) struct DigInput {
    pressed_in_game: bool,
    last_sent: Option<SurvivalAim>,
}

pub(super) fn reset_input(mut input: ResMut<DigInput>) {
    *input = DigInput::default();
}

pub(super) fn input(
    buttons: ToolButtons,
    eyes: Query<&Transform, (With<Player>, Without<AwaitingSpawn>)>,
    target: Res<Aim>,
    bridge: Res<SimBridge>,
    report: Res<SimReport>,
    mut sequence: Local<u64>,
    mut hold: ResMut<DigInput>,
) {
    let Some(state) = report.survival else {
        return;
    };
    let aim = eyes.single().ok().and_then(|eyes| {
        let origin = eyes.translation;
        let direction = *eyes.forward();
        let hit = target.0?;
        Some(SurvivalAim {
            origin,
            direction,
            hit,
        })
    });
    if buttons.just_pressed(Action::Dig) {
        hold.pressed_in_game = true;
    }
    hold.pressed_in_game &= buttons.pressed(Action::Dig);
    let held = aim.filter(|_| hold.pressed_in_game);
    if held != hold.last_sent {
        bridge.send(SimCommand::DigHeld {
            life: state.life,
            aim: held,
        });
        hold.last_sent = held;
    }
    if buttons.just_pressed(Action::Place)
        && let Some(aim) = aim
    {
        *sequence += 1;
        bridge.send(SimCommand::PlaceCarried {
            life: state.life,
            sequence: *sequence,
            aim,
        });
    }
}

pub(super) fn inventory_window(
    mut contexts: EguiContexts,
    bridge: Res<SimBridge>,
    report: Res<SimReport>,
    elements: Res<Elements>,
    mut policy: ResMut<InputPolicy>,
    settings: Res<Settings>,
) -> Result {
    let Some(state) = report.survival else {
        return Ok(());
    };
    let inv = state.inventory;
    let mut selected = inv.selected;
    let mut grams = inv.grams;
    hotbar_window(
        contexts.ctx_mut()?,
        "Inventory",
        &mut policy,
        |ui, inventory_open| {
            let mut index = usize::from(selected);
            hotbar_selector(ui, &mut index, &settings.bindings);
            selected = index as u8;
            let mut slot = inv.hotbar[usize::from(selected)];
            if inventory_open {
                egui::Grid::new("inventory slots").show(ui, |ui| {
                    for (i, stack) in inv.slots.iter().enumerate() {
                        let label = stack.map_or_else(
                            || "Empty".to_owned(),
                            |cell| elements.get(cell.element).name.clone(),
                        );
                        ui.selectable_value(&mut slot, i as u8, format!("{} · {label}", i + 1));
                        if i % 6 == 5 {
                            ui.end_row();
                        }
                    }
                });
            } else {
                ui.weak(format!(
                    "{} opens inventory",
                    settings.bindings.label(Action::Inventory)
                ));
            }
            if let Some(stack) = inv.slots[usize::from(slot)] {
                let rule = elements.get(stack.element);
                ui.label(format!("{} · {} g", rule.name, stack.mass_grams));
                if inventory_open {
                    ui.add(
                        egui::DragValue::new(&mut grams)
                            .range(1..=stack.mass_grams.min(rule.full_cell_grams()))
                            .suffix(" g"),
                    );
                } else {
                    ui.label(format!("Place {grams} g"));
                }
            } else {
                ui.label("Empty");
            }
            if selected != inv.selected
                || slot != inv.hotbar[usize::from(selected)]
                || grams != inv.grams
            {
                bridge.send(SimCommand::SelectCarried {
                    life: state.life,
                    selected,
                    slot,
                    grams,
                });
            }
        },
    );
    Ok(())
}
