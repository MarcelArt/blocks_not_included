# Step 52 · Fog the view in the eye Cell's fluid

Read [shared conventions](CONVENTIONS.md) and [Bevy 0.20 notes](BEVY-0.20-NOTES.md). Index: [Phase 5](README.md#phase-5--fluid-visuals-and-viscosity).

**Prerequisites**: step 50, for `EyeFluid`, `gas_opacity`, the cloud shader, and the hiding of the eye's gas.

## Goal

When the camera is in a fluid, the world is seen through it. Distance fog in that fluid's colour fades far things into it and leaves near things clear.

- **Gas at the eye.** The fog's strength per metre is `gas_opacity` of the eye Cell's Mass. This is the same rule that would have drawn that gas as cloud, which step 50 hides.
- **Liquid at the eye.** When the eye is below a liquid's surface, the strength per metre is the liquid's `tint`. Liquids now use `tint` for this: Water 0.15 (dense blue) and Magma 0.9 (nearly opaque orange). This closes step 13's deferred "Underwater".
- **No fog.** Vacuum, a solid, or an eye above a liquid's surface give no fog.
- **Easing.** Changes of colour and strength ease over 0.3 s, so crossing from Oxygen into Carbon Dioxide blends the fog while the CO₂ cloud is swapped out at once.
- **Clouds.** Clouds of other gases are fogged by the same fog.
- **Overlays.** While an Overlay is shown there is no fog.
- **Console.** The console variable `fog` (1 by default) turns it off.

In Oxygen at one atmosphere, the open air becomes a faint blue aerial haze: 0.005 × √0.5 ≈ 0.0035 per metre, so about 30% at 100 m. Retune Oxygen's tint in step 53 if it reads too strong.

## Starting point

- [src/render/eye.rs](../../src/render/eye.rs) (step 50): `EyeFluid(Option<(ElementId, u32)>)` is updated every frame. It already returns a liquid when the eye is below its surface (`liquid_fill`).
- [src/world/gas.rs](../../src/world/gas.rs) (step 50): `gas_opacity(mass_grams, element)`.
- [crates/sim/src/element.rs](../../crates/sim/src/element.rs): `Element::tint`, whose doc (after step 50) speaks only of gases.
- [assets/elements.ron](../../assets/elements.ron): Water and Magma have no `tint`.
- [assets/shaders/clouds.wesl](../../assets/shaders/clouds.wesl) (step 50): returns premultiplied colour without fog.
- [src/player/mod.rs](../../src/player/mod.rs) `spawn_player`: the camera has no fog.
- [src/overlay/mod.rs](../../src/overlay/mod.rs): `ShownOverlay(Option<Overlay>)`.
- Bevy: `bevy_pbr-0.20.1/src/fog.rs` defines `DistanceFog { color, directional_light_color, falloff }` and `FogFalloff::Exponential { density }`. `StandardMaterial` applies it unless `fog_enabled` is false. `pbr_functions.wesl` has `apply_fog`.

Files to create: `src/render/view_fog.rs`.

Files to modify:

- `src/render/mod.rs`
- `src/player/mod.rs`
- `assets/shaders/clouds.wesl`
- `crates/sim/src/element.rs` (doc comment only)
- `assets/elements.ron`
- `crates/sim/tests/elements.rs`
- `src/debug_panel/console.rs`
- `src/debug_panel.rs`

## Design

1. **What the fog should be** (`view_fog.rs`, pure):

   ```rust
   /// The fog to see through: a linear colour and an exponential density per metre.
   #[derive(Clone, Copy, Debug, PartialEq)]
   pub struct FogLook { pub color: [f32; 3], pub density: f32 }

   /// The fog for an eye in `fluid`: a gas fogs by `gas_opacity` of its Mass, a liquid by its
   /// tint. `None` (no fog) for no fluid or an untinted one. Opacity per metre α becomes an
   /// exponential density of −ln(1 − α), so one metre of fog hides α of what lies behind it.
   pub fn fog_for(fluid: Option<(ElementId, u32)>, elements: &ElementTable) -> Option<FogLook>
   ```

   Clamp α to at most 0.99 before the logarithm.

2. **Easing** (`view_fog.rs`, pure):

   ```rust
   /// One frame of easing the shown fog toward `target` over `FOG_EASE` (0.3 s). Toward no fog,
   /// only the density falls, so the colour doesn't flash. Once the density reaches 0, `None`.
   pub fn ease_fog(shown: Option<FogLook>, target: Option<FogLook>, dt: f32) -> Option<FogLook>
   ```

   - Use a linear approach that reaches the target in exactly 0.3 s from where it started: track the starting value and move by `dt ÷ 0.3` of the gap at the start.
   - When there was no fog, the shown fog starts at the target colour with density 0.

   **Decided while implementing (2026-12-12): the ease is a value with state.** The signature above can't track where an ease started, so it became `FogEase::step(&mut self, target, dt) -> Option<FogLook>`. `FogEase` holds the fog shown when the target last changed, the target, and how far through the 0.3 s it is. A new target, such as a gas's Mass changing each Tick, starts a new 0.3 s ease from the fog shown. Within 1e-4 of its end an ease is taken as over, since frame times add up to 0.3 s only to within `f32` rounding. The test `a_new_target_eases_from_the_fog_shown` pins the restart.

3. **Applying it** (`view_fog.rs`). A system runs in `Update` after `track_eye_fluid`. It takes the target from `fog_for(eye.0, …)`, or `None` when `FluidEffects::fog` is off or an Overlay is shown. It eases the shown fog, then writes the player camera's `DistanceFog`:
   - `color` is the shown colour with alpha 1.
   - `directional_light_color` is `Color::NONE`.
   - `falloff` is `FogFalloff::Exponential { density }`, with density 0 when there is no fog.

   Insert `DistanceFog` with density 0 when the camera spawns (`player/mod.rs`), so the system only ever mutates it.

4. **Fogging the clouds** (`clouds.wesl`). Apply the view's fog to each cloud fragment at the distance of its first contributing sample. Use `apply_fog` from `bevy_pbr::pbr_functions`, or its formula if it needs PBR inputs the material lacks. Without this, clouds would show crisply through thick fog.

5. **Liquids' tint** (`element.rs`, `elements.ron`).
   - The doc of `Element::tint` gains: "For a liquid, how opaque one metre of it is to an eye beneath its surface."
   - Set Water `tint: 0.15` and Magma `tint: 0.9`.
   - Validation already allows 0–1 for every Phase.

6. **Console variable `fog`** (0 or 1), as step 46 added `glide`.

## Tests

Run `cargo test -p blocks_not_included --lib render::view_fog` and `cargo test -p sim --test elements`, then `cargo test --workspace`.

`src/render/view_fog.rs`:

1. **`a_gas_fogs_by_its_opacity_at_its_mass`**:
   - Setup: Steam (tint 0.25, one atmosphere 600 g) at 1,200 g.
   - Expected: colour (0.95, 0.95, 0.95) and density −ln(1 − 0.25) ≈ 0.2877.
   - Expected: at 600 g, α = 0.25 × √0.5 ≈ 0.1768 and density ≈ 0.1945. Tolerance 1e-4.
2. **`a_liquid_fogs_by_its_tint`**:
   - Water at tint 0.15 gives density −ln 0.85 ≈ 0.1625.
   - Magma at tint 0.9 gives −ln 0.1 ≈ 2.3026.
3. **`no_fluid_or_an_untinted_one_gives_no_fog`**: `None` gives `None`, and so does a gas with tint 0.
4. **`the_fog_eases_to_a_new_fluid_in_0_3_s`**:
   - Setup: from Oxygen's look to Carbon Dioxide's.
   - Expected: after 0.15 s the colour and density are halfway, and after 0.3 s (in steps of 1/60 s) they equal the target.
5. **`leaving_a_fluid_fades_density_only`**:
   - Setup: from Water's look to `None`.
   - Expected: the colour stays Water's while the density falls, and after 0.3 s the result is `None`.
6. **`entering_a_fluid_from_none_starts_clear`**: the first eased frame has the target colour and a density of about `target × dt ÷ 0.3`.

`crates/sim/tests/elements.rs`:

7. **Extend `every_gas_is_tinted_in_the_shipped_file`** into `every_fluid_is_tinted_in_the_shipped_file`: Water 0.15, Magma 0.9, and the gases as before. Solids are 0.

## Done when

- [ ] Tests 1–7 pass, and `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.
- [ ] **In game**:
  - Outdoors in Oxygen, distant terrain fades into a faint blue haze.
  - Step into a Carbon Dioxide pocket. Within a third of a second, the view fogs dark and the distant Oxygen clouds are fogged too.
- [ ] **In game**:
  - Dive into a Water pool. The view turns blue and rock walls fade with distance.
  - Surface: the fog clears as soon as the eyes are above the surface.
  - In Magma, the view is almost opaque orange.
- [ ] **In game**:
  - Inside a Steam cloud, the view is white-fogged and the Steam itself isn't drawn as cloud.
  - An Overlay removes the fog, and `fog 0` turns it off.
- [ ] The README row for step 52 reads **done**.
