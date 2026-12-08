# Step 40 · Scale the interface with the window

Read [shared conventions](CONVENTIONS.md) and the [Bevy version notes](BEVY-0.20-NOTES.md). Index: [Phase 4 follow-ups](README.md#phase-4-follow-ups).

**Prerequisites**: none. Steps 41–44 don't depend on this step, but step 41's console font sizes assume it.

## Goal

At 1920 × 1080 the interface has been drawn at the same size in points as at 1280 × 720, so it looks small. After this step every egui surface scales with the window: menus, HUD, hotbar, Survival inventory, Sandbox palette, Debug Console and the F3 panel. **Auto** draws 1080p at 150% and 1440p at 200%, and never goes below 100%. The player can override it in Settings → Display. The step ends when the setting is saved, loaded and applied. Layout is redesigned only where clipping at the new scale forces it.

## Starting point

- The game draws all of its UI with bevy_egui 0.43.1 (egui 0.36.2). There is no `bevy_ui` text. Every egui context is styled once by `atlas::style` in [src/menu/atlas.rs](../../src/menu/atlas.rs), registered in `MenuPlugin` (`PreUpdate`, [src/menu/mod.rs:44](../../src/menu/mod.rs)).
- bevy_egui sets egui's `native_pixels_per_point` from the window's OS scale factor. Nothing sets egui's zoom, so one point equals one logical pixel at every window size. `EguiContextSettings` has no scale field in 0.43, so the zoom must go through `egui::Context::set_zoom_factor`. egui multiplies `native_pixels_per_point` by it, and the change takes effect on the next pass.
- egui's `Options::zoom_with_keyboard` defaults to `true`, so Ctrl + `+`/`-` already changes the zoom behind the game's back.
- Layout code sizes itself from `ctx.viewport_rect()`, which is measured in points. Examples: `compact = height < 500.` in [src/debug_panel.rs](../../src/debug_panel.rs), and the slot size clamps in [src/tools/survival.rs](../../src/tools/survival.rs). Zooming shrinks the viewport in points, so those rules keep working as long as it stays at least 640 × 360 points, the minimum the UI was checked at in step 39.
- Settings: `Display` in [src/settings/mod.rs](../../src/settings/mod.rs) (`show_fps`, `mode`, `window_size`, serde, derives `Eq`). `StoredSettings::read` in [src/settings/store.rs](../../src/settings/store.rs) copies each `Display` field and checks `window_size`. The Display section of the settings page is `display_section` in [src/menu/settings_page.rs](../../src/menu/settings_page.rs).

Files to modify: `src/settings/mod.rs`, `src/settings/store.rs`, `src/menu/settings_page.rs`, `src/menu/atlas.rs`, `src/menu/mod.rs`, `tests/settings.rs`.

## Design

1. **The setting** (`src/settings/mod.rs`). Add a new type and a new field on `Display`. The field gets `#[serde(default)]`, so settings files written before this step load as Auto and `SETTINGS_VERSION` stays 2.

   ```rust
   /// How large the interface is drawn: chosen from the window's height, or a fixed percentage.
   #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
   pub enum InterfaceScale {
       #[default]
       Auto,
       Percent(u16),
   }

   impl InterfaceScale {
       pub const CHOICES: [InterfaceScale; 7] = [
           Self::Auto, Self::Percent(75), Self::Percent(100), Self::Percent(125),
           Self::Percent(150), Self::Percent(175), Self::Percent(200),
       ];
       /// The height in logical pixels that Auto draws at 100%.
       pub const AUTO_BASE_HEIGHT: f32 = 720.0;
       /// The smallest area, in points, every screen was laid out for (step 39).
       pub const MIN_POINTS: Vec2 = Vec2::new(640.0, 360.0);

       /// egui's zoom factor for a window of `logical` size. It is never so large that the
       /// interface has less than `MIN_POINTS` to lay out in.
       pub fn zoom(self, logical: Vec2) -> f32 {
           let fits = (logical / Self::MIN_POINTS).min_element().max(0.5);
           match self {
               Self::Auto => (logical.y / Self::AUTO_BASE_HEIGHT).clamp(1.0, fits.max(1.0)),
               Self::Percent(p) => (f32::from(p) / 100.0).min(fits),
           }
       }

       pub fn label(self) -> String { /* "Auto", "75%", … */ }
       pub fn check(self) -> Result<(), String> { /* only CHOICES */ }
   }
   ```

   Add `#[serde(default)] pub interface_scale: InterfaceScale` to `Display`. Have `Settings::check` call `interface_scale.check()` and report a failure under `"display"`.

2. **Loading** (`src/settings/store.rs`, in `StoredSettings::read`). Copy `display.interface_scale` only when `check()` passes. Otherwise report `SettingsProblem::Invalid { setting: "display", … }` and keep Auto, as an invalid `window_size` is handled now.

3. **Applying it** (`src/menu/atlas.rs`, new system `apply_interface_scale`; register it in `MenuPlugin` in `PreUpdate`, after `atlas::style`). Each frame, read `Settings` and the primary window's logical size (`window.resolution.size()`). Compute `zoom`, and call `ctx.set_zoom_factor` only when it differs from `ctx.zoom_factor()`. In `atlas::style`, also set `ctx.options_mut(|o| o.zoom_with_keyboard = false)`, so the setting is the only thing that controls zoom.

   ```rust
   pub(super) fn apply_interface_scale(
       settings: Res<Settings>,
       window: Option<Single<&Window, With<PrimaryWindow>>>,
       mut contexts: Query<&mut EguiContext>,
   ) {
       let Some(window) = window else { return };
       let zoom = settings.display.interface_scale.zoom(window.resolution.size());
       for mut context in &mut contexts {
           let ctx = context.get_mut();
           if ctx.zoom_factor() != zoom {
               ctx.set_zoom_factor(zoom);
           }
       }
   }
   ```

   This runs off the applied `Settings`, not the settings page's draft. The scale changes when the player applies the page, as the window mode does.

4. **Settings page** (`display_section` in `src/menu/settings_page.rs`). Add an "Interface scale" row to the `display settings` grid. It is a `ComboBox` over `InterfaceScale::CHOICES` with `label()`, and the Auto entry also shows the percentage it currently resolves to, e.g. "Auto (150%)". Below the grid, show a weak note when a fixed choice is clamped to fit the window, e.g. "200% is reduced to 160% to fit this window".

5. **Check the screens at the new scale.** At 1920 × 1080 with Auto, open each screen step 39 listed and fix any layout that uses fixed point sizes and now clips. Examples are fixed `width(220.0)` combo boxes and the `PANEL_WIDTH` of 320 points. The 640 × 360 point floor means nothing has less room than before.

## Tests

`tests/settings.rs`, through the public `blocks_not_included::settings` interface. Run with `cargo test --test settings`.

- **Zoom table** (new test `interface_scale_follows_window_height_and_never_overflows_the_minimum_layout`). Call `InterfaceScale::zoom` with literal sizes:
  - Auto: 1280×720 → 1.0; 1920×1080 → 1.5 (1080 / 720); 2560×1440 → 2.0; 640×360 → 1.0; 800×450 → 1.0 (never below 100%).
  - `Percent(75)` at 640×360 → 0.75.
  - `Percent(200)` at 1280×720 → 2.0 (fits: min(1280/640, 720/360) = 2).
  - `Percent(200)` at 1024×600 → 1.6 (min(1024/640 = 1.6, 600/360 ≈ 1.67)).
  - `Percent(150)` at 640×360 → 1.0.
- **Round trip**: extend `every_setting_round_trips_through_the_file` so the `Display` it builds cycles through `InterfaceScale::CHOICES` as well.
- **Old files**: extend `missing_settings_take_their_defaults_without_complaint` with a version 2 file whose `display` has no `interface_scale`. It loads as `InterfaceScale::Auto` with no problem reported.
- **Invalid value**: extend `each_invalid_setting_is_reported_and_takes_its_default_while_the_rest_are_kept` with `interface_scale: Percent(120)`. The load reports `display` as invalid and keeps Auto, and the other display fields keep their values.

Manual checks (`cargo run`):

1. Settings → Display → Window size 1280 × 720, Interface scale Auto. Main menu text and buttons look as they did before this step.
2. Borderless fullscreen on a 1920 × 1080 screen. The menu, the Survival HUD, hotbar and inventory, and the F3 panel are all 1.5× larger, and none of them clip.
3. Set 75%, apply: everything shrinks at once. Set 200% in a 1024 × 600 window: the page reads "reduced to 160%", and the settings page still fits.
4. Ctrl + `+` does not change the size.

## Done when

- [x] Auto draws every egui screen at 150% at 1920 × 1080 and at 100% at 1280 × 720 and 640 × 360.
- [x] Settings → Display offers Auto and 75–200%. The choice is saved, survives a restart, and is never applied so large that the screen has less than 640 × 360 points.
- [x] Settings files from before this step load as Auto without a reported problem.
- [x] The tests above pass; `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.

## Results

A temporary harness drove the real window and captured each screen. At 1920 × 1080 borderless fullscreen, Auto resolves to 150% and leaves 1280 × 720 points, the same layout area step 39 checked. The main menu, Settings page, Survival HUD, hotbar and inventory, Sandbox palette, F3 panel and Debug Console all draw 1.5× larger, and none of them clip, so no layout needed changing. At 1280 × 720, Auto stays at 100%. In a 1024 × 600 window, 200% reads "reduced to 160%" (640 × 375 points) and the page fits. Applying 75% shrinks everything in the next frame. Ctrl + `+` is covered by `zoom_with_keyboard = false`, and `apply_interface_scale` would undo any other zoom on the next frame anyway. All 393 workspace tests pass, and workspace Clippy reports no warnings.
