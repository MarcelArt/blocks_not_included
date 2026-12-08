use super::*;
use crate::sim_bridge::SurvivalAim;
use bevy_egui::{EguiContexts, egui};
use sim::{Arrangement, HOTBAR_SLOTS, INVENTORY_SLOTS};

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

/// What a click on slot `index` does in the open inventory, given the stack in hand: pick up the
/// stack there, put the one in hand down there, or with Shift, move the stack there between the
/// Hotbar and storage. A stack picked up stays in its slot until it is put down.
fn click_slot(
    held: &mut Option<(u32, u8)>,
    life: u32,
    index: u8,
    occupied: bool,
    shift: bool,
) -> Option<Arrangement> {
    match held.take() {
        Some((_, source)) if source != index => Some(Arrangement::Drop {
            source,
            destination: index,
        }),
        // Put back down where it came from.
        Some(_) => None,
        None if shift && occupied => Some(Arrangement::QuickMove { slot: index }),
        None => {
            if occupied {
                *held = Some((life, index));
            }
            None
        }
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
    let life = state.life;
    if held.0.is_some_and(|(held_life, _)| held_life != life) {
        held.0 = None;
    }
    let arrange = |arrangement| bridge.send(SimCommand::ArrangeInventory { life, arrangement });
    hotbar_window(contexts.ctx_mut()?, "Inventory", &mut policy, |ui, open| {
        if !open {
            held.0 = None;
        }
        ui.spacing_mut().item_spacing.x = 3.;
        let viewport = ui.ctx().viewport_rect();
        let height_limit = if open {
            ((viewport.height() - 214.) / 5.).clamp(16., 46.)
        } else {
            36.
        };
        let size = ((viewport.width() - 64.) / 9.).clamp(16., height_limit);
        let shift = ui.input(|i| i.modifiers.shift);
        let mut clicked_slot = false;
        let mut hovered = None;
        // Slots `first` to `first + 8` as one row. The Hotbar row shows key digits and Mass.
        let mut row = |ui: &mut egui::Ui, first: u8| {
            let hotbar = first < HOTBAR_SLOTS;
            ui.horizontal(|ui| {
                for index in first..first + HOTBAR_SLOTS {
                    let cell = inv.slots[usize::from(index)];
                    let carrying = held.0 == Some((life, index));
                    let key = hotbar.then(|| {
                        let action = Action::HOTBAR[usize::from(index)];
                        (usize::from(index), settings.bindings.label(action))
                    });
                    let response = slots::slot(
                        ui,
                        if carrying { None } else { cell },
                        &elements,
                        key,
                        carrying || (hotbar && index == inv.selected),
                        size,
                        hotbar,
                    );
                    if !open {
                        continue;
                    }
                    if response.hovered() {
                        hovered = Some(index);
                    }
                    if response.clicked() {
                        clicked_slot = true;
                        if let Some(arrangement) =
                            click_slot(&mut held.0, life, index, cell.is_some(), shift)
                        {
                            arrange(arrangement);
                        }
                    }
                }
            });
        };
        if open {
            ui.label(format!(
                "{} / {INVENTORY_SLOTS} slots occupied",
                inv.slots.iter().flatten().count()
            ));
            ui.weak(
                "Click a stack to pick it up, then a slot to put it down. Shift+click moves a \
                 stack between storage and the hotbar; a hotbar key over a slot swaps them.",
            );
            for first in (HOTBAR_SLOTS..INVENTORY_SLOTS).step_by(usize::from(HOTBAR_SLOTS)) {
                row(ui, first);
            }
            ui.add_space(6.);
            ui.strong("Hotbar");
        }
        row(ui, 0);
        if open && !ui.ctx().text_edit_focused() {
            let pointer_captured = ui.ctx().egui_wants_pointer_input();
            if let Some(key) = Action::HOTBAR
                .iter()
                .position(|&action| actions.shortcut_pressed(action, pointer_captured))
            {
                let key = key as u8;
                match hovered {
                    Some(slot) => {
                        if held
                            .0
                            .is_some_and(|(_, source)| source == slot || source == key)
                        {
                            held.0 = None;
                        }
                        arrange(Arrangement::SwapWithHotbar { slot, key });
                    }
                    None => bridge.send(SimCommand::SelectHotbar {
                        life,
                        selected: key,
                    }),
                }
            }
        }
        if let Some(stack) = inv.selected_stack() {
            let rule = elements.get(stack.element);
            let limit = stack.mass_grams.min(rule.full_cell_grams()).max(1);
            let mut grams = inv.grams.clamp(1, limit);
            ui.horizontal(|ui| {
                ui.strong(format!(
                    "{} · {}",
                    rule.name,
                    crate::readout::format_mass(stack.mass_grams)
                ));
                ui.label("Place");
                if open {
                    let response = ui.add(
                        egui::DragValue::new(&mut grams)
                            .range(1..=limit)
                            .suffix(" g"),
                    );
                    if response.changed() {
                        bridge.send(SimCommand::PlacementMass { life, grams });
                    }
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
        // A click anywhere but a slot puts the stack in hand back where it was.
        if !clicked_slot && ui.input(|i| i.pointer.primary_clicked()) {
            held.0 = None;
        }
        if let Some((_, source)) = held.0
            && let Some(stack) = inv.slots[usize::from(source)]
            && let Some(pos) = ui.ctx().pointer_hover_pos()
        {
            slots::cursor(ui, pos, elements.get(stack.element));
        }
    });
    Ok(())
}
