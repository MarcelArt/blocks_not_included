use super::*;
use crate::sim_bridge::SurvivalAim;
use bevy_egui::{EguiContexts, egui};

#[derive(Resource, Default)]
pub(super) struct DigInput {
    pressed_in_game: bool,
    last_sent: Option<SurvivalAim>,
}

#[derive(Resource, Default)]
pub(super) struct HeldStack(Option<(u32, u8)>);

pub(super) fn reset_input(mut input: ResMut<DigInput>, mut held: ResMut<HeldStack>) {
    held.0 = None;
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
    (settings, actions): (Res<Settings>, ActionInput),
    mut held: ResMut<HeldStack>,
) -> Result {
    let Some(state) = report.survival else {
        held.0 = None;
        return Ok(());
    };
    let inv = state.inventory;
    if held.0.is_some_and(|(life, _)| life != state.life) {
        held.0 = None;
    }
    hotbar_window(contexts.ctx_mut()?, "Inventory", &mut policy, |ui, open| {
        let mut selected = inv.selected as usize;
        let mut binding = inv.hotbar[selected];
        let mut grams = inv.grams;
        let mut handled = false;
        ui.spacing_mut().item_spacing.x = 3.;
        let viewport = ui.ctx().viewport_rect();
        let height_limit = if open {
            ((viewport.height() - 214.) / 5.).clamp(16., 46.)
        } else {
            36.
        };
        let size = ((viewport.width() - 64.) / 9.).clamp(16., height_limit);
        if open {
            ui.label(format!(
                "{} / 36 slots occupied",
                inv.slots.iter().flatten().count()
            ));
            ui.weak("Pick up a stack, then click an inventory or hotbar slot.");
            for (row, cells) in inv.slots.chunks(9).enumerate() {
                ui.horizontal(|ui| {
                    for (col, &cell) in cells.iter().enumerate() {
                        let index = (row * 9 + col) as u8;
                        let carrying = held.0 == Some((state.life, index));
                        let response = slots::slot(
                            ui,
                            if carrying { None } else { cell },
                            &elements,
                            None,
                            carrying,
                            size,
                        );
                        if response.clicked() {
                            handled = true;
                            if let Some((_, source)) = held.0.take() {
                                if source != index {
                                    bridge.send(SimCommand::SwapCarried {
                                        life: state.life,
                                        source,
                                        destination: index,
                                    });
                                }
                            } else if cell.is_some() {
                                held.0 = Some((state.life, index));
                            }
                        }
                    }
                });
            }
            ui.separator();
            ui.strong("Hotbar");
        } else {
            held.0 = None;
        }
        ui.horizontal(|ui| {
            for (i, action) in Action::HOTBAR.into_iter().enumerate() {
                let index = inv.hotbar[i];
                let response = slots::slot(
                    ui,
                    inv.slots[index as usize],
                    &elements,
                    Some((i, settings.bindings.label(action))),
                    selected == i,
                    size,
                );
                if open
                    && (response.clicked()
                        || (!ui.ctx().text_edit_focused()
                            && actions
                                .shortcut_pressed(action, ui.ctx().egui_wants_pointer_input())))
                {
                    handled = true;
                    selected = i;
                    if let Some((_, source)) = held.0.take() {
                        binding = source;
                    } else {
                        binding = index;
                        if response.clicked() && inv.slots[index as usize].is_some() {
                            held.0 = Some((state.life, index));
                        }
                    }
                }
            }
        });
        if let Some(stack) = inv.slots[binding as usize] {
            let rule = elements.get(stack.element);
            let limit = stack.mass_grams.min(rule.full_cell_grams());
            grams = grams.min(limit);
            ui.horizontal(|ui| {
                ui.strong(format!(
                    "{} · {}",
                    rule.name,
                    crate::readout::format_mass(stack.mass_grams)
                ));
                ui.label("Place");
                if open {
                    ui.add(
                        egui::DragValue::new(&mut grams)
                            .range(1..=limit)
                            .suffix(" g"),
                    );
                } else {
                    ui.label(format!("{grams} g"));
                }
            });
        } else {
            ui.weak(format!(
                "Empty slot · {} opens inventory",
                settings.bindings.label(Action::Inventory)
            ));
        }
        if selected != inv.selected as usize
            || binding != inv.hotbar[selected]
            || grams != inv.grams
        {
            bridge.send(SimCommand::SelectCarried {
                life: state.life,
                selected: selected as u8,
                slot: binding,
                grams,
            });
        }
        if !handled && ui.input(|i| i.pointer.primary_clicked()) {
            held.0 = None;
        }
        if let Some((_, source)) = held.0
            && let Some(stack) = inv.slots[source as usize]
            && let Some(pos) = ui.ctx().pointer_hover_pos()
        {
            slots::cursor(ui, pos, elements.get(stack.element));
        }
    });
    Ok(())
}
