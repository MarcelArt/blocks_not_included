# Step 37 · Connect the hotbar, palette and tool controls

Read [shared conventions](CONVENTIONS.md) and the [Phase 4 scope](../phase-4-plans.md). For game code consult the [Bevy version notes](BEVY-0.20-NOTES.md).

**Prerequisites** — 36.

## Goal

Use the same inventory key and mouse buttons naturally in either mode.

## Implementation

1. In src/settings/bindings.rs and src/tools route left click to dig and right click to place the selected Element. Survival uses timed digging and carried Mass. Sandbox digs instantly and supplies unlimited solids, liquids and gases. Give the Heat Brush a separate rebindable hold action in Sandbox.
2. Use keys 1–9 to select the hotbar. The inventory action opens the 36-slot Survival inventory with hotbar assignment and placement Mass controls, or the Sandbox palette with Element assignment. Keep selection visible after closing.
3. Migrate the legacy 1–4 tool bindings in src/settings/store.rs. Keep unrelated custom bindings, handle conflicts through the settings editor and ensure open menus, inventory and console capture input through src/input_policy.rs.

## Seams and tests

- Extend tests/bindings.rs and tests/settings.rs with defaults and a legacy customized profile. Test digits 1 and 9, reassignment, brush release and no edits behind open UI.
- Run both modes with the same inputs. Assign a liquid and a gas to Sandbox slots and place each. Assign a Survival slot outside the first nine and place from it.

## Done when

- [x] Both modes support remapping and all nine selections through normal game input.
