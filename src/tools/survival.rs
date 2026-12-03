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
    policy: Res<InputPolicy>,
) -> Result {
    let Some(state) = report.survival else {
        return Ok(());
    };
    let inv = state.inventory;
    let mut selected = inv.selected;
    let mut grams = inv.grams;
    egui::Window::new("Inventory")
        .interactable(!policy.gameplay)
        .show(contexts.ctx_mut()?, |ui| {
            ui.horizontal(|ui| {
                for i in 0..9 {
                    ui.selectable_value(&mut selected, i, (i + 1).to_string());
                }
            });
            let mut slot = inv.hotbar[usize::from(selected)];
            ui.add(egui::Slider::new(&mut slot, 0..=35).text("Inventory slot"));
            if let Some(stack) = inv.slots[usize::from(slot)] {
                let rule = elements.get(stack.element);
                ui.label(format!("{} · {} g", rule.name, stack.mass_grams));
                ui.add(
                    egui::DragValue::new(&mut grams)
                        .range(1..=stack.mass_grams.min(rule.full_cell_grams()))
                        .suffix(" g"),
                );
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
        });
    Ok(())
}
