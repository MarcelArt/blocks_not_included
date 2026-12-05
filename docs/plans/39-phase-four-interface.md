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

- [x] The approved direction covers every game screen and both playthroughs pass in development and release builds.

## Implementation and evidence

The player selected [Field Atlas](39-directions/direction-approved.md). The menu landscape, paper panels, serif headings and moss focus treatment extend through World creation, the catalog and confirmations, pause/save, settings and rebinding, the console and diagnostics. The HUD keeps the crosshair legible against terrain and reports the selected Element, placement Mass, dig progress and action refusals. Survival displays health, body temperature, breath and the cause of harm.

A Survival inventory click holds a reference to the stack until the next click. Another inventory square swaps the two stacks, preserving every shortcut to either one. A hotbar square binds the carried stack. A click outside the slots or closing the inventory returns it to its source. The worker applies inventory changes between Ticks. The existing World format preserves the order and shortcuts on reload. Sandbox supplies Element icons from the World's rules and retains per-slot placement Mass and temperature.

### In-game captures

| Screen | 640 × 360 | 1280 × 720 |
|---|---|---|
| Survival by day | [Day](../../output/phase-four-interface/day-640x360.webp) | [Day](../../output/phase-four-interface/day-1280x720.webp) |
| Survival by night | [Night](../../output/phase-four-interface/night-640x360.webp) | [Night](../../output/phase-four-interface/night-1280x720.webp) |
| All 36 slots occupied | [Inventory](../../output/phase-four-interface/inventory-640x360.webp) | [Inventory](../../output/phase-four-interface/inventory-1280x720.webp) |
| Other screens | [Debug panel and Element Overlay](../../output/phase-four-interface/diagnostics-640x360.webp) · [Heat damage](../../output/phase-four-interface/survival-danger.webp) | [Launch](../../output/phase-four-interface/main-menu.webp) · [Sandbox palette](../../output/phase-four-interface/sandbox-palette.webp) |

Captures use isolated test Worlds. The full-inventory fixture starts with 36 populated slots. The Survival playthrough starts with an empty inventory, digs Dirt, binds it, places carried Mass, saves and reloads. The Sandbox playthrough assigns Granite, places it and heats it. The graphical checks also exercised a remapped inventory key, temperature damage and respawn. Workspace tests cover menu input capture, settings, saves and worker-side Mass transfers.

Both playthroughs passed in development and optimized release builds. The release Survival check dug 4,500,000 g of Dirt, moved the stack to slot 36, bound it to key 9, placed seven 1 g Cells, and reopened with 4,499,993 g. The private test World temporarily used lower gravity to climb out of the excavation, then restored 25 m/s² before placement. [Held stack on the cursor](../../output/phase-four-interface/carried-stack.webp). The release Sandbox check placed Granite and applied the Heat Brush. All 392 workspace tests passed and workspace Clippy reported no warnings.
