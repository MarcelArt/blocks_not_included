# Sim Sandbox implementation plans

Give these to an agent one at a time, in order, for example: "implement docs/plans/02-gas-flow.md". Each step file names its prerequisites and points the agent to [CONVENTIONS.md](CONVENTIONS.md). When an agent finishes a step, it marks that step **done** in the table below.

| Step | Crate | Status |
|---|---|---|
| 00 Heat conduction: built before these plans, so it has no plan file. Code: [heat.rs](../../crates/sim/src/heat.rs); tests: [tests/heat.rs](../../crates/sim/tests/heat.rs) | sim | done |
| [01 Element model and data file](01-element-model.md) | sim | done |
| [02 Gas flow](02-gas-flow.md) | sim | done |
| [03 Liquid flow](03-liquid-flow.md) | sim | done |
| [04 Phase Transitions](04-phase-transitions.md) | sim | done |
| [05 Tick pipeline, Edits, Settled Chunks](05-tick-pipeline.md) | sim | done |
| [06 Active Region and Dormant Chunks](06-active-region.md) | sim | done |
| [07 World generation](07-world-generation.md) | worldgen | done |
| [08 Performance](08-performance.md): busy 76 ms, settled 44 ms (target 10 ms missed: the world never comes to rest; a region at rest takes 0.07 ms), per Tick on 3 threads | sim, worldgen | done |
| [09 Sim thread bridge](09-sim-bridge.md) | game | done |
| [10 Rendering solid Cells](10-solid-rendering.md) | game | done |
| [11 First-person controller](11-player-controller.md) | game | done |
| [12 God tools and palette](12-god-tools.md) | game | done |
| [13 Liquids and gases on screen](13-fluid-rendering.md) | game, sim | done |
| [14 Overlays and crosshair readout](14-overlays-readout.md) | game | done |
| [15 Debug panel and hot reload](15-debug-hot-reload.md) | game, sim | done |

Steps 01–08 can be tested without opening a window. From step 10 on, each step ends with a list of things for you to check in the running game.

## Phase 2A

[Phase scope and agreed behavior](../phase-2a-plans.md). Steps 16–18 can be checked headlessly. Steps 19–23 also have in-game checks.

| Step | Crate | Status |
|---|---|---|
| [16 Simulation checkpoint](16-simulation-checkpoint.md) | sim, worldgen, game | done |
| [17 World save storage and catalog](17-world-save-storage.md) | game, sim, worldgen | done |
| [18 World sessions and pause](18-world-sessions.md) | game | done |
| [19 Main menu and saving in play](19-menus-and-saving.md) | game | done |
| [20 Settings and bindings](20-settings-and-bindings.md) | game | done |
| [21 Flight, Run, Sneak, and pool exits](21-movement-controls.md) | game | done |
| [22 Solid Element textures](22-solid-textures.md) | game | done |
| [23 Liquid Element textures](23-liquid-textures.md) | game | done |

## Block art and Run controls

These independent follow-ups use the existing [Element and Phase terminology](../../CONTEXT.md).

| Step | Observable result | Status |
|---|---|---|
| [24 Distinct solid block sprites](24-solid-block-sprites.md) | All four solid materials are identifiable by pattern in grayscale during play. | implemented · separate sunlight and shade captures pending |
| [25 Tap Run while moving forward](25-tap-run.md) | A Run tap sustains forward running until Forward is released, Sneak is pressed, or a block obstructs horizontal movement. | implemented · in-game check pending |

## Phase 3

[Phase scope and later milestones](../phase-3-plans.md). Steps 26–28 record the prototype. Steps 29–31 remove planetary takeoff and make wrapped terrain the default. Phase 4 introduces Survival on the wrapped Planet from step 31.

| Step | Crate | Status |
|---|---|---|
| [26 Walkable X/Z wrap](26-wrapped-planet.md) | sim, worldgen, game | done |
| [27 Simulation across the wrap](27-wrapped-simulation.md) | sim, worldgen, game | done |
| [28 Seamless takeoff and landing](28-seamless-planetary-flight.md) | game, worldgen | done · experiment superseded by step 29 |
| [29 Remove planetary takeoff](29-remove-planetary-takeoff.md) | game | done · in-game check with step 31 |
| [30 Generate seamless wrapped terrain](30-generate-wrapped-terrain.md) | worldgen | done |
| [31 Use wrapped Planets in New Game and saves](31-default-wrapped-planets.md) | game, sim, worldgen | done |

## Phase 4

[Scope, decisions and suggested tuning](../phase-4-plans.md). Begin after step 31.

| Step | Status |
|---|---|
| [32 Choose a Game Mode at World creation](32-world-modes.md) | done |
| [33 Light the Planet through day and night](33-daylight.md) | done |
| [34 Move matter displaced by player actions](34-player-displacement.md) | done |
| [35 Breathe, exchange heat and respawn](35-survival-physiology.md) | done · in-game check pending |
| [36 Dig, carry and place solid matter](36-survival-inventory.md) | done |
| [37 Connect the hotbar, palette and tool controls](37-mode-controls.md) | done |
| [38 Control play through the Debug Console](38-debug-console.md) | done |
| [39 Redesign the complete game interface](39-phase-four-interface.md) | done |

## Phase 4 follow-ups

Requested after step 39 and agreed in conversation. Steps 40 and 41 are game-only. Steps 42–44 change `crates/sim` and are tested at its seam first. Step 43 needs step 42; the others are independent and can land in any order.

Shared decisions:

- **Clearing**, **Hotbar** and **Inventory** are defined in [CONTEXT.md](../../CONTEXT.md). Clearing is the player-action counterpart of **Displacement**, which is unchanged.
- Placing never deletes matter ([ADR 0004](../adr/0004-integer-gram-mass.md)): a sealed pocket refuses with "Overpressurized". Sandbox Edits are unchanged.
- Step 44 bumps the World save format to revision 8 ([ADR 0005](../adr/0005-world-saves-store-chunk-overrides.md)). Older Survival saves keep every stack in its slot.
- Deferred: splitting stacks, a Mass cap per stack, gameplay console commands such as `give`, game log messages in the console, console history saved to disk, a dark console theme, pausing the World while the console is open.

| Step | Observable result | Status |
|---|---|---|
| [40 Scale the interface with the window](40-interface-scale.md) | At 1920 × 1080 every screen draws at 150%. Settings → Display → Interface scale offers Auto or 75–200%, never so large that less than 640 × 360 points remain. | done |
| [41 Make the Debug Console work like a Source engine console](41-source-console.md) | A movable, resizable monospace console with a scrollback log, history, Tab completion and suggestions, `cmdlist`/`find`/`clear`, and `gravity 12`-style commands. The console key also closes it. | done |
| [42 Clear a Cell along neighbouring fluid](42-clearing.md) | Placing a solid into air, water or pooled gas succeeds whenever the fluid can merge within 8 Cells. A sealed pocket shows "Overpressurized" and nothing changes. | done |
| [43 Breathe only with the head in Oxygen](43-breathe-only-in-oxygen.md) | Outside Oxygen the body holds its breath ("Holding breath · N s") and suffocates after 10 s. A held breath goes out once, back in Oxygen. | done |
| [44 Make the Hotbar the first nine Inventory slots](44-hotbar-inventory-slots.md) | Keys 1–9 select slots 1–9, stacks move, merge or swap as in Minecraft, the hotbar shows each stack's Mass, and older saves keep every stack in place. | done |
