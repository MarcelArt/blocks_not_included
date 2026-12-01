# Step 39 · Redesign the complete game interface

Read [shared conventions](CONVENTIONS.md) and the [Phase 4 scope](../phase-4-plans.md). For game code consult the [Bevy version notes](BEVY-0.20-NOTES.md).

**Prerequisites** — 32–38 for final integration; visual exploration can begin after 32.

## Goal

Give the complete journey from launch to respawn one approved visual direction.

## Implementation

1. Use huashu-design to present three distinct directions before implementing the redesign. Show the main menu, a dense inventory state and a HUD over representative terrain in each. Obtain the player’s choice. Use imagegen for original game assets where the selected direction needs them.
2. Inventory the existing src/menu, lifecycle, settings, tools, overlay, readout and debug surfaces. Apply the chosen design to main menu, World creation/mode choice, load catalog and errors, pause/save, settings/rebinding, Survival inventory, Sandbox palette, hotbar, HUD, console and debug panel. Preserve existing actions, confirmations, overlays and keyboard navigation.
3. Show selected Element and Mass, dig progress, placement amount and rejection reasons at the point of action. Make health, body temperature and breath danger readable in Survival. Handle long World names, all 36 slots occupied, empty states, low resolution, and contrast against bright sky or dark terrain.

## Seams and tests

- Exercise New Game → Survival → dig → bind → place → save → reopen, and Sandbox → palette → place → heat. Check menu escape/focus restoration, changed bindings, full inventory, damage and respawn.
- Capture representative screens at the minimum supported window size and a common widescreen size, by day and night. Verify overlay and debug visibility, no clipping and no input leaking through menus.

## Done when

- [ ] The approved direction covers every game screen and both playthroughs pass in development and release builds.
