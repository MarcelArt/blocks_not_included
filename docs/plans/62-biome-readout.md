# Step 62 · Show the Biome in the readout

Read [shared conventions](CONVENTIONS.md). Index: [Phase 6](README.md#phase-6--a-livelier-planet).

**Prerequisites**: [61](61-biomes.md), which makes `worldgen::Biome` and `Generator::biome` public.

## Goal

The top-right readout shows a line **Biome · Desert** (or Temperate, or Tundra) for the column the player stands in. It updates as the player crosses a border. It shows in both the compact layout (short windows) and the full one. It is hidden while a panel hides the readout, and for a World that has no generator, such as the simulation set up in tests with a plain `ChunkSource`. This step is game-only.

## Starting point

- [src/sim_bridge.rs](../../src/sim_bridge.rs):
  - `SimReport` (line 188) is the resource the simulation thread sends each Tick, holding `sandbox_body`, `target_rate`, `tick`, `tick_duration`, `stats` and `survival`. It is inserted at line 652 and sent at line 1551.
  - The worker struct holds `sim: Simulation`, `generation: Option<Generation>` (around line 1062) and the focus. `focus_on` is at line 1434, and the Active Region follows `SimFocus` through `follow_focus` (line 902).
  - `Generation` (line 256) holds `seed`, `elements` and `bounds`. `Generation::generator()` (line 265) builds a `worldgen::Generator`, which is cheap enough to do once, not per Tick.
- [src/readout.rs](../../src/readout.rs):
  - `draw_readout` (line 110) reads `SimReport` already (for the Body window).
  - It draws the "Readout" window anchored `RIGHT_TOP`. It prints FPS when `settings.display.show_fps`, then either the compact target line (`viewport_rect().height() < 500` without Alt) or the full "Target"/"At head" sections through `cell_rows` (line 253).
  - It returns early while `policy.panel.is_some()`.
- No game code knows about Biomes yet.

Files to modify: `src/sim_bridge.rs`, `src/readout.rs`.

## Design

1. **Report it** (`sim_bridge.rs`). Add a field, documented as the Biome of the focus column, or `None` without a generator:

   ```rust
   pub struct SimReport {
       // …
       /// The Biome of the column the focus stands in, or `None` for a World with no generator.
       pub biome: Option<worldgen::Biome>,
   }
   ```

   The worker keeps `biomes: Option<worldgen::Generator>`, built once from `generation` when the worker starts or restores. (The `Generator` inside the `Simulation` is behind a `Box<dyn ChunkSource>`.) When it sends a report, it sets `biome: self.biomes.as_ref().map(|g| g.biome(focus.x, focus.z))`. The lookup samples three 2D noise fields at most, so it's cheap enough to do every Tick. Use `None` in the initial resource at line 652.

2. **Draw it** (`readout.rs`). Right after the FPS line, before the compact/full branch, so both layouts show it:

   ```rust
   if let Some(biome) = report.biome {
       ui.label(format!("Biome · {}", biome.name()));
   }
   ```

## Tests

Run `cargo test --workspace`.

1. In `src/sim_bridge.rs`'s test module, next to the existing bridge tests that drive a `SimBridge`/worker to a report:
   - **`a_generated_world_reports_the_biome_at_its_focus`**: a generated World (`SimStart::generated` with the shipped Elements and seed 13). The first report's `biome` is `Some(Biome::Temperate)`, because spawn is always Temperate. After `focus_on` a Desert column, found by scanning `Generator::biome` along x for seed 13, and one Tick, it's `Some(Biome::Desert)`.
   - **`a_world_without_a_generator_reports_no_biome`**: a simulation started with `SimStart::fresh` from a plain `ChunkSource` reports `None`.
   - Drive the worker the way the existing tests in the `#[cfg(test)]` module (line 1696) do.
2. Manual check in game, in the **Done when** list. egui output isn't unit-tested elsewhere in `readout.rs`.

## Done when

- [ ] `SimReport::biome` exists and is filled every Tick from the focus column.
- [ ] Tests in item 1 pass, `cargo test --workspace` passes, and `cargo clippy --workspace --all-targets` is clean.
- [ ] **In game** (new World):
  - The readout shows "Biome · Temperate" at spawn.
  - Flying across a border changes it within a Tick of crossing.
  - It shows with a short window (compact layout) and a tall one.
  - It's hidden while the pause menu or another panel is open.
- [ ] The README row for step 62 reads **done**.
