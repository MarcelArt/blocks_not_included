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

## Phase 5 · Fluid visuals and Viscosity

Agreed in conversation from a chat request with reference screenshots in the style of Oxygen Not Included. Its requirements are carried into the steps below. Liquids and gases should look less blocky. Falling liquid should show as rain, with swirls where it spills over an edge and where it lands. Gases should show as clouds whose opacity follows Mass and which visibly move. Magma should flow slowly. Step 45 changes `crates/sim`. Steps 46–55 are game-side, except that step 47 also exports one rule from `crates/sim`, and step 55 exports the Atmosphere's gas from `crates/worldgen`.

Shared decisions:

- **Viscosity** and **Falling** are defined in [CONTEXT.md](../../CONTEXT.md).
- **Snapshots only.** Every effect is derived on the game side from the latest Cell snapshot and the one before it. The simulation exports no flow data ([ADR 0007](../adr/0007-fluid-visuals-from-cell-snapshots.md)). Swimming and every other physics rule keep the per-Cell surface from `liquid_fill`. Only the drawing changes.
- **Every gas is visible**, except the Atmosphere's gas (never drawn as cloud; seen from inside it as a haze of the Atmosphere's own strength, 0.001 here, step 55) and the one in the eye Cell (shown as view fog instead). `tint` is opacity per metre at two atmospheres (2 × Density × 1 m³): Oxygen 0.04 (raised from step 53's 0.001 in step 55, so an Oxygen pocket shows on a Planet with another Atmosphere), Hydrogen 0.04, Carbon Dioxide 0.12, Steam 0.25. Clouds are drawn out to 64 m and fade over the last 16 m. Step 54 stops them sooner where the eyes' view fog leaves only 2% of what lies beyond, but never nearer than 16 m.
- **Art.** Made with the `aseprite:studio` skill at 32 px per metre, in white and greys so each liquid's colour tints it. Sources go in `art/fluids/` and exports in `assets/textures/`. `liquids.png` and `solids.png` keep their 16 px.
- **Overlays.** While an Overlay is shown, liquid effects, swirls, clouds and view fog are all hidden.
- **Console.** Each effect gets a game-side console variable when its step lands: `glide`, `rain`, `slopes`, `swirls`, `clouds`, `cloud_distance` and `fog`.
- **Frame budget.** In steady play with a waterfall and a Steam cloud in view, the mean frame time grows by at most 2 ms over the step 44 build. If it doesn't fit, step 53 lowers `cloud_distance` to 32 m.
- **Existing Worlds.** Development builds restore a World with the Element table it was saved with (`RulesPolicy::AsSaved`), so older Worlds keep runny Magma and their old tints. No save format or rules revision changes.
- **Deferred:** drifting motes in gas, sound, a Settings menu option for effects, crossfading clouds when the eyes cross into another gas, exact flows from the simulation, Viscosity affecting player movement, ripple rings where rain lands on a pool, and drift for gas that swaps layers by Density (the Mass gradient doesn't show it).

| Step | Observable result | Needs | Status |
|---|---|---|---|
| [45 Give liquids a Viscosity](45-liquid-viscosity.md) | Magma spreads ten times slower than Water and stops in a crust at least 10% of a Cell deep. Water behaves as before. | — | done |
| [46 Glide liquid surfaces between Ticks](46-glide-liquid-surfaces.md) | Liquid surfaces rise and fall smoothly over each 0.2 s Tick instead of jumping five times a second. | — | done |
| [47 Draw Falling liquid as rain](47-falling-liquid-rain.md) | A Falling Cell shows as tinted streaks scrolling down at 8 m/s, denser with more Mass, instead of a box. Magma rain glows. | 46 | done |
| [48 Slope liquid surfaces](48-slope-liquid-surfaces.md) | Neighbouring liquid surfaces join in ramps, a thin sheet tapers to the ground at its rim, and the texture drifts downhill. | 46, 47 | done |
| [49 Swirl where liquid spills and lands](49-spill-and-landing-swirls.md) | An animated swirl shows at each lip and landing while liquid pours, sized by how much falls, and fades in and out over 0.3 s. | 47 | done |
| [50 Draw gases as clouds](50-gas-clouds.md) | Every gas except the eye Cell's shows as a soft, billowing cloud, faint when thin and denser with more Mass. It replaces the tinted gas faces. | — | done |
| [51 Show gas moving between Cells](51-gas-cloud-motion.md) | Cloud density blends across each Tick, and the billows drift from fuller Cells toward emptier ones. | 46, 50 | done |
| [52 Fog the view in the eye Cell's fluid](52-eye-fluid-fog.md) | With the eyes in a gas, Water or Magma, distance fog takes that fluid's colour, thicker with more Mass, easing over 0.3 s. | 50 | done |
| [53 Hold fluid visuals to the frame budget](53-fluid-visuals-frame-budget.md) | Measured A/B frame times with every effect on and off, within the 2 ms budget, with results recorded. | 45–52 | within budget · Oxygen tint retuned · CO₂ look check open |
| [54 March faint gas cheaply](54-faint-gas-clouds.md) | With the eyes in Carbon Dioxide, frames take at most 3 ms longer than with `clouds 0` (55 ms longer in step 53), and the faint Oxygen haze looks the same. | 53 | faint path and fog reach in · CO₂ case 48.8 ms against 13.6 ms with `clouds 0`, target not met · carried to step 55 |
| [55 Draw the Atmosphere as haze, not cloud](55-atmosphere-haze.md) | The Atmosphere's gas is never drawn as cloud, only as a haze from inside it, so with the eyes in Carbon Dioxide frames take at most 3 ms longer than with `clouds 0`. Oxygen's tint rises to 0.04, so a pocket of it shows where it isn't the Atmosphere. | 54 | done |

## Phase 6 · A livelier Planet

Agreed in conversation from a chat request: Grass on Dirt, ores and Sand, a shallower floor, gas that stays under the ceiling, and Biomes with their own starting temperatures. Its requirements are carried into the steps below. Steps 56–58 change `crates/sim`, steps 59–61 `crates/worldgen`, and steps 62–65 the game. Land step 56 first: its in-game check uses a World saved before step 59, which stops older saves opening.

Shared decisions:

- **Loose**, **Falling** (now covering Loose solids), **Biome** and the sealed-ceiling **Atmosphere** are defined in [CONTEXT.md](../../CONTEXT.md).
- **Mass.** Gas no longer leaves the world (step 56). God-tool Edits are the only exception left to Mass conservation, and [CONVENTIONS.md](CONVENTIONS.md) is updated to say so.
- **Elements.** Fourteen are appended to `assets/elements.ron` (step 57): Grass, Sand, Sandstone, Coal Ore, Copper Ore, Iron Ore, Gold Ore, Molten Copper, Molten Iron, Molten Gold, Copper, Iron, Gold and Perlite.
  - Ores melt into their molten metal, which freezes into the refined metal. Coal never changes.
  - Dig time becomes the `dig_ticks` field.
  - A Phase Transition may lead into the same Phase, so Grass withers into Dirt above 333.15 K.
  - The Element table is saved as RON text, so the save `FORMAT` stays 8.
- **World.** The world runs from y = −128 to 256 for the sandbox and the Planet alike: a Bedrock floor, an 8-Cell Magma band at 1600 K, a 3-Cell Perlite shell with holes here and there where the ground reaches the Magma, and ground that warms 2 K per Cell (step 59).
  - Ores replace Granite by height (step 60).
  - Temperate, Desert and Tundra Biomes set the surface Elements and temperatures, blend over about 32 Cells, and always put spawn in Temperate (step 61).
- **Existing Worlds.** Steps 59, 60 and 61 bump `worldgen::RULES_REVISION` to 3, 4 and 5. Worlds saved earlier show as incompatible, and that is accepted.
- **Art.** The 13 new solid tiles are drawn with the `aseprite:studio` skill at 16 px, in full colour (step 64). Sources go in `art/solids/`, and `art/solids/pack.py` packs them into `assets/textures/solids.png`.
  - The four existing tiles stay greyscale and tinted.
  - Grass is Minecraft style: green top, fringed sides, Dirt bottom (step 63).
  - Molten metals reuse Magma's liquid texture and glow (step 65).
- **Deferred:**
  - Grass spreading, or dying when covered.
  - Drawing Sand falling smoothly between Ticks, and Sand sliding into piles.
  - Coal burning, and slag from melting ore.
  - Snow, ores that depend on the Biome, Perlite walls at Biome borders, and surface lakes.
  - Air that cools with height, and a taller Active Region (it stays 4 × 2 × 4).
  - Keeping pre-step-59 Worlds loadable, new liquid art for molten metals, a glow colour per molten metal, and hotbar icons for the new solids.

| Step | Observable result | Needs | Status |
|---|---|---|---|
| [56 Seal the world's ceiling and find the rising Steam](56-seal-the-ceiling.md) | Steam that rises to y = 255 stays there with every gram, and nothing is ever shown above it. The reproduction of the user's "Steam at y ≈ 400" is recorded and any fault it found is fixed. | — | done |
| [57 Add Grass, ores, Sand, metals and Perlite](57-new-elements.md) | Fourteen new Elements place from the palette. Copper Ore heated past 1358 K becomes Molten Copper, which cools into Copper. Dig times come from `elements.ron`. | — | in-game check pending |
| [58 Make Loose solids fall](58-loose-sand-falls.md) | Digging out the block under a stack of Sand drops the whole stack one Cell per Tick. Sand sinks through Water and rests on Magma. | 57 | in-game check pending |
| [59 Raise the floor to y = −128 over a hot Magma band](59-shallow-floor.md) | A new World has Bedrock at −128, Magma at 1600 K above it and a Perlite shell over that, with holes here and there where the Magma shows. Older Worlds show as incompatible. | 57, after 56 | done |
| [60 Generate ore veins](60-ore-veins.md) | Coal near the surface, Copper and Iron deeper, and rare Gold near the shell, in blobs a few Cells across. | 57, 59 | in-game check pending |
| [61 Generate Temperate, Desert and Tundra Biomes](61-biomes.md) | You spawn on Grass. A few hundred metres away lie Sand dunes over Sandstone at 45 °C and an Ice sheet at −20 °C, with temperatures blending at their borders. | 57, 58, 59, 60 | done |
| [62 Show the Biome in the readout](62-biome-readout.md) | The top-right readout shows "Biome · Desert" for the column you stand in. | 61 | done |
| [63 Give solids per-face, full-colour tiles](63-per-face-solid-tiles.md) | Grass has its own top and side tiles over Dirt. Side tiles stand upright, and the atlas holds 17 bands within the GPU's texture limit. | 57 | done |
| [64 Draw the new solid tiles](64-solid-tile-art.md) | All 13 new solids have finished, seamless pixel-art tiles, identifiable in a greyscale capture. | 63 | done |
| [65 Make molten metals glow like Magma](65-molten-metal-glow.md) | Pools and rain of Molten Copper, Iron and Gold glow and light their surroundings, each in its own tint. | 57 | done · in-game check pending |

## Edits that land mid-Tick

Agreed in conversation after measuring how long a player Edit takes to reach the screen. In the Sandbox World of seed 42, an Edit that arrived while a Tick ran waited for the rest of that Tick: up to 100–200 ms under the game's own load.

Two fixes landed first, without a plan step, in commit `ebb143e`:
- The report after every Tick no longer adds up every loaded Cell's Mass. Each Chunk keeps a running total.
- The canonical-address check on every neighbour step no longer divides. It had cost the dev build a third of its gas time.

Together they took the Tick from ~67 ms to ~55 ms on a quiet machine. Under load, the median wait fell from 119 ms to 6–37 ms, but the slowest Edits still waited about a whole Tick. [tests/edit_latency.rs](../../tests/edit_latency.rs) measures it (ignored by default; run it with `--ignored --nocapture`). These steps let Edits apply between a Tick's stages, so none waits for more than one stage. Step 66 changes `crates/sim`, and step 67 the game.

Shared decisions:

- **Edit** in [CONTEXT.md](../../CONTEXT.md) now applies "between Ticks, or partway through one". The decision and its trade-offs are in [ADR 0008](../adr/0008-edits-apply-partway-through-a-tick.md), which amends [ADR 0003](../adr/0003-bevy-free-background-sim.md).
- **Stages.** A Tick runs in five stages: heat; gas layering and Displacement; gas spreading; liquid; then Loose solids, Phase Transitions and settling. The longest is about 13 ms on a quiet machine. `Simulation::tick()` runs all five and gives the same result as before.
- **Commands mid-Tick.** Edit, PlaceCarried, DigHeld, Body, SelectHotbar, ArrangeInventory, PlacementMass and LoadAround apply between stages. Focus is recorded, and the Active Region follows it once the Tick ends. Every other command waits for the Tick to end and holds back everything sent after it, so a capture still holds every Edit sent before it and none after.
- **What the game receives.** The edited Chunk, as it stands mid-Tick, partly ahead of its neighbours until the Tick's own update arrives.
- **Survival digs** complete before the Tick's stages, so the dug Cell reaches the game as the Tick starts.
- **Acceptance.** On a quiet machine, the slowest Edit takes under 25 ms. With `EDIT_LATENCY_BUSY_THREADS=5`, the median is under 15 ms and the 90th percentile under 50 ms. Both are measured by hand, not in CI.
- **Deferred:**
  - Generating Chunks off the simulation thread. While render distance loads after a World opens, each Chunk takes ~13 ms (up to 35 ms) between commands.
  - Splitting liquid into more stages.
  - Sending the game every Chunk changed so far in the Tick, or only the Cells an Edit changed.

| Step | Observable result | Needs | Status |
|---|---|---|---|
| [66 Run a Tick in stages](66-tick-in-stages.md) | `Simulation::begin_tick` and `advance_tick` run a Tick five stages at a time. Gas placed after the heat stage spreads in that same Tick, and `tick()` gives the same Cells as before. | — | done |
| [67 Apply Edits between a Tick's stages](67-bridge-edits-mid-tick.md) | Placing and digging while walking shows no pause. The slowest Edit reaches the view in under 25 ms on a quiet machine, and a finished Survival dig lets gas in during the same Tick. | 66 | done · in-game check pending |
