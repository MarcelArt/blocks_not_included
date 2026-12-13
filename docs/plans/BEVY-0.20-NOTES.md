# Bevy 0.20 notes for game steps

The workspace uses **Bevy 0.20.1**, released in October 2026. Most tutorials and snippets online target older versions. Check every Bevy API you write against one of two sources: Context7 (`/bevyengine/bevy/v0.20.1`), or the examples downloaded with the crate under `~/.cargo/registry/src/*/bevy-0.20.1/examples/`. The migration guides live at <https://bevy.org/learn/migration-guides/0-19-to-0-20/> and `…/0-18-to-0-19/`.

## Crate versions known to work with Bevy 0.20 (checked 2026-11-22)

| Crate | Version | Note |
|---|---|---|
| `bevy_egui` | 0.43 | uses egui 0.36 |
| `bevy-inspector-egui` | 0.38 | needs bevy_egui 0.43 |
| `binary-greedy-meshing` | 0.6.4 | engine-agnostic; see below |

## `binary-greedy-meshing`

- Its README says only 62³ chunks are supported. That is out of date: 0.6.4 has `Mesher<const CS: usize>`, so `Mesher::<32>` fits our 32³ Chunks.
- Input is a padded `(CS+2)³` array of `u16`, holding one layer of neighbour Cells on every side. The value 0 means empty.
- Read the crate source (`pad_linearize`, `MeshData`/`Mesher`, and the `quads` encoding) before you rely on index order. It is not the same as `sim`'s Chunk order.

## APIs that changed recently

- **Render graph (0.19):** render-graph nodes became ordinary systems in the `RenderGraph` schedule. Use `StandardMaterial` with vertex colours wherever it is enough, and avoid custom render passes.
- **Shaders (0.20):** shaders that use imports or defines must be **WESL** (`.wesl`), with `import a::b;` and `@if(X)`. GLSL was removed. Plain WGSL without directives still works.
- **Meshes:**
  - `Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)` drops the CPU copy after upload.
  - Spawn meshes with `Mesh3d` and `MeshMaterial3d`.
  - `MeshAabb::compute_aabb` was renamed to `get_aabb`.
- **Translucency:** 0.20 adds `Material::enable_oit` (order-independent transparency) for overlapping translucent faces.
- **Extraction:** the `ExtractComponent` and `ExtractResource` derives now need `#[extract_app(RenderApp)]`.
- **Buffered events:** these are `Message`s (`MessageWriter` / `MessageReader`), separate from observer `Event`s. Confirm against 0.20 before using them.

## Found in step 10

- **Ambient light** is the `GlobalAmbientLight` resource. `AmbientLight` is now a per-camera component that overrides it.
- **Free camera.** `bevy::camera_controller::free_camera::{FreeCamera, FreeCameraPlugin}` needs Bevy's `free_camera` feature. Step 10 enabled it for its temporary camera.
- **Frame-time measurements.** The default `WinitSettings::game()` caps an unfocused window at 60 Hz. Insert `WinitSettings::continuous()` before measuring, or a window without focus looks slow.
- **Light levels.** See step 10's lighting decision for values that keep flat colours readable under the default exposure.

## Found in step 11

- **Cursor capture.** `CursorOptions` is a component of its own on the window entity, not a field of `Window`. Use `Single<&mut CursorOptions, With<PrimaryWindow>>` and set `grab_mode` and `visible`. On X11, `CursorGrabMode::Locked` falls back to `Confined`.
- **Mouse look.** The `bevy::input::mouse::AccumulatedMouseMotion` resource holds the whole movement since the last frame, in `delta`. Don't scale it by time.
- **`Single` that stops matching.** Once its filter stops matching, a system taking `Single<…>` is skipped without a warning. Step 11 relies on this for its `With<AwaitingSpawn>` spawn system.
- **The `free_camera` feature is gone,** along with step 10's temporary camera.
- **Agent checks in a real window.**
  - A system in `PreUpdate`, ordered `.after(bevy::input::InputSystems)`, can `press` and `release` keys on `ButtonInput<KeyCode>`. Every game system then sees them as held.
  - `commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path))`, from `bevy::render::view::screenshot`, saves a frame.
- **Vulkan loader errors.** Two `ERROR wgpu_hal::vulkan::instance … liblsfg-vk-layer.so` lines at startup come from a Vulkan layer installed on this laptop, not from the game. They are harmless.

## Found in step 12

- **`bevy_egui` 0.43.1** (egui 0.36.2) is in, with default features off except `render` and `default_fonts`. Add `EguiPlugin::default()` once, in `main.rs`; it attaches itself to the player's camera.
  - Draw UI from a system in the `EguiPrimaryContextPass` schedule that returns `Result` and calls `contexts.ctx_mut()?`.
  - egui 0.36 names: `egui::Panel::left/right/top/bottom` for side panels, and `Slider::from_get_set(range, |value| …)`, which shows one unit (°C) while storing another (K).
- **Who has the pointer.** `bevy_egui::input::EguiWantsInput` is written in `PostUpdate`, so systems in `Update` see the previous frame's value. Its `wants_any_pointer_input()` is already true while the pointer only hovers over a window.
- **Captured cursor and egui.** On X11 the hidden cursor still moves, and egui would let it hover over and press a window. Draw windows with `.interactable(false)` while the cursor is captured: egui's hit-testing skips them, so egui never wants the pointer.
- **Using up a click.** `ButtonInput::clear_just_pressed(button)` hides the press from systems that run later in the frame. `capture_cursor` uses it.
- **Gizmos.** `gizmos.cube(transform, color)` and `gizmos.sphere(Isometry3d::from_translation(centre), radius, color)`, drawn from `Update`.
- **Agent checks.** Presses made on `ButtonInput` don't reach egui, which reads input messages. In a window without focus, `Window::cursor_position()` is `None`.

## Found in step 13

- **Translucent `StandardMaterial`.**
  - With `AlphaMode::Blend`, vertex colours multiply the base colour, alpha included. A white base therefore lets each vertex's alpha set its opacity.
  - Blend pipelines don't write depth, so every overlapping face in a mesh shows, blended in index order.
  - Blend meshes still cast shadows: the shadow pass treats them as `MAY_DISCARD`. Add `bevy::light::NotShadowCaster` to stop that.
  - `cull_mode: None` with `double_sided: true` shows a face from both sides, lit correctly from each.
- **OIT** needs `OrderIndependentTransparencySettings` on the camera. `Material::enable_oit` already defaults to `true`, so `StandardMaterial` takes part once the camera has the setting.
- **Measuring frame time on this laptop.**
  - The Steam client can take a whole core in the background, and the laptop slows as it warms up, so runs drift over time. Build the A and B versions as separate binaries, and alternate their runs.
  - To run a built example outside `cargo run`, set `LD_LIBRARY_PATH` to `target/debug/deps` plus the toolchain's `lib/rustlib/x86_64-unknown-linux-gnu/lib` (`dynamic_linking` needs both), and `BEVY_ASSET_ROOT` to a folder holding `assets/`.
- **Dev profile.** The game crate is built at opt-level 1, where a call to a non-generic function from another crate isn't inlined unless that function is `#[inline]`. Mark any small `sim` function the game calls for every Cell `#[inline]`.

## Found in step 14

- **Run conditions.** The combinator is `or_else`, not `or`: `resource_changed::<A>.or_else(resource_changed::<B>)`. It short-circuits, so the second condition doesn't run, or update its change ticks, on frames when the first holds.
- **Hiding meshes.**
  - `Mesh3d` requires `Visibility` (the camera's visibility plugin registers it), so every mesh entity has one to set.
  - To hide entities spawned during `Update` before they are drawn, set `Visibility` in `PostUpdate`, ordered `.before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)`.
  - A `Visibility::Hidden` mesh casts no shadow.
- **Translucent meshes that show where a value changes.**
  - `binary-greedy-meshing`'s `fast_mesh` with an all-zero opaque mask, and every non-zero value in the transparent mask, gives faces wherever the value changes, on both sides, merged greedily.
  - Keep back faces culled: from any side, only the face pointing at the camera shows.
- **egui.**
  - `ctx.viewport_rect()` is the whole window; `content_rect()` leaves out safe-area insets.
  - `ctx.layer_painter(egui::LayerId::new(egui::Order::Background, id))` paints over the 3D scene but under egui's windows.
  - `egui::Rgba::from_rgb` takes linear colours, and `Color32::from(rgba)` converts them for display.
- **Agent checks.** `Query<(), (With<Player>, Without<AwaitingSpawn>)>::single().is_ok()` tells a harness when the player has spawned. Allow about 30 s after spawn before measuring frame times: render distance is still loading and meshing before then, and frames run 20–25 ms.

## Found in step 15

- **Hot reload.** The game crate's default `dev` feature turns on `bevy/file_watcher`, so `cargo run` watches `assets/`. The watcher waits 300 ms for a burst of file events to end before reloading.
- **Two loaders for one extension.** Both simulation files are `.ron`. Their loaders claim no extension, and `AssetServer::load::<A>(path)` then chooses the loader by asset type alone.
- **Failed reloads.**
  - A reload that fails writes an `AssetLoadFailedEvent<A>` message, and the asset keeps its previous value in `Assets<A>`. The next successful reload writes `AssetEvent::Modified`, not `Added`.
  - To show the loader's own message, without the server's wrapping (which names the loader's type), match `AssetLoadError::AssetLoaderError(e)` and call `e.error().downcast_ref::<YourError>()`.
  - The asset server also logs its own `error!` for every failed reload. It then retries the load without the asset type, which a loader that claims no extension can't serve, and logs `Could not find an asset loader matching: Asset Type: None`. Both are harmless.
- **Messages in tests.** To read a game `Message` from a test that drives `app.update()`, add a system that copies it into a resource: messages are cleared after two frames.
- **egui.** `ui.add_enabled(enabled, egui::Button::new(label))` greys out a button.

## Found while relighting caves (after step 15)

- **Sky light that depends on the normal.** An `EnvironmentMapLight` on the camera lights every PBR material by its surface normal.
  - `EnvironmentMapLight::hemispherical_gradient(images, top, mid, bottom)` builds one with the same shade on all four sides.
  - For a different shade per side, build a 1×1 `Image` with 6 layers and `texture_view_descriptor: Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::Cube), .. })`. Its layers are in wgpu's order: +x, −x, +y, −y, +z, −z. `Rgba8Unorm` texels work.
  - Diffuse light is about texel × `intensity`, on the same scale as `GlobalAmbientLight::brightness`.
  - `GlobalAmbientLight` still adds on top, so set it to `GlobalAmbientLight::NONE`.
- **Texture types** (`Extent3d`, `TextureDimension`, `TextureFormat`, `TextureViewDescriptor`, `TextureViewDimension`) are under `bevy::render::render_resource`.
- **Point lights.** The shadow switch is `PointLight::shadow_maps_enabled`. `EntityCommands::with_child(bundle)` hangs one from the camera.

## Found in step 18

- **States.**
  - `StatesPlugin` (in `DefaultPlugins`; add `bevy::state::app::StatesPlugin` to `MinimalPlugins` in tests) puts the `StateTransition` schedule after `PreUpdate`. A `NextState` set in `PreUpdate` therefore takes effect before `Update` in the same frame. One set during `Update` waits for the next frame.
  - `init_state` enables state-scoped entities by itself. Spawn with `DespawnOnExit(State::Variant)`.
  - Sub-states: `#[derive(SubStates, …)]` with `#[source(Parent = Parent::Variant)]`, then `app.add_sub_state::<S>()`. `State<S>` exists only while the source state matches. Exit schedules run leaf first, enter schedules root first.
  - `NextState` is an enum, `Unchanged | Pending(S) | PendingIfDifferent(S)`, so a system can read a transition requested earlier in the frame. `set` runs the transition schedules even when the state stays the same; `set_if_different` doesn't.
  - `OnTransition { exited, entered }` exists.
- **Run conditions and missing resources.** The executor evaluates run conditions before validating the system's parameters. A system gated by `in_state` can therefore take a resource that exists only in that state.
  - All of a system's conditions, from separate `run_if` calls and from its sets, are evaluated every frame without short-circuiting.
  - A condition that takes a missing `Res` panics through the default error handler. Use `resource_exists_and_changed` or `in_state(…).and_then(…)`, which does short-circuit. (The combinator is `and_then`, like `or_else`; there is no `and`.)
- **Commands.** `impl Command for T` needs `type Out = ();`. From a test, `app.world_mut().commands().queue(c)` then `app.world_mut().flush()`.
- **egui's primary context** goes only to the first camera ever spawned: `setup_primary_egui_context_system` remembers in a `Local`. A camera spawned later, as when a World reopens, needs `PrimaryEguiContext` inserted by hand. Set `EguiGlobalSettings { auto_create_primary_context: false, .. }` so no other camera takes it first.
- **Asset events** (`AssetEvent<A>`) are written in `PostUpdate`. A system in `Update` reads events from the previous frame's changes.
- **Headless test apps.**
  - The god tools' `Gizmos` need `bevy::gizmos::GizmoPlugin`. That plugin also needs `init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>()`.
  - Chunk meshes need `AssetPlugin`, `init_asset::<Mesh>()` and `init_asset::<StandardMaterial>()`.
  - A camera with `PrimaryEguiContext` spawns without egui's plugin.
  - `InputPlugin` turns `KeyboardInput` and `MouseButtonInput` messages into `ButtonInput` presses. Its `window` field can be any entity.
- **Input.** `ButtonInput::reset_all()` clears pressed, just pressed and just released. A button still physically held then reads as up until it is pressed again, and its release sends no `just_released`. `Window::focused` defaults to `true`.

## Found in step 19

- **The window's close button.** `WindowPlugin { close_when_requested: false, .. }` leaves `WindowCloseRequested` messages to the game: nothing closes until it writes `AppExit`. A plugin that reads them should `add_message::<WindowCloseRequested>()` itself, so headless tests (no `WindowPlugin`) can send them. `App::should_exit()` reports an `AppExit` written in the last two frames.
- **A clock for tests.** `TimeUpdateStrategy::ManualDuration(d)` moves `Time<Real>` by exactly `d` each `app.update()`. `Time<Virtual>` (the plain `Time`) clamps each step to `max_delta`, 250 ms by default, so count play time in `Time<Real>`. Set it to `Duration::ZERO` while a test waits in real time, so play time doesn't creep.
- **egui 0.36.**
  - A button's label follows its parent `Ui`'s layout: inside `ui.vertical_centered(…)`, a wide button's label is centred; otherwise it sits on the left.
  - `CentralPanel::show` now takes a `Ui`, not a `Context`. A centred `egui::Window` with `.title_bar(false)` and `.anchor(Align2::CENTER_CENTER, …)` works as a full-screen menu's page.
  - `egui::Modal::new(id).backdrop_color(…).show(ctx, …)` dims everything behind it and takes the pointer. Its response's `should_close()` can be ignored.
  - `TextEdit::id(id)` plus `ui.memory_mut(|m| m.request_focus(id))` focuses a field that only appears next frame.
  - One-line text that may run long: `LayoutJob::single_section(text, TextFormat::simple(font, color))` with `job.wrap = TextWrapping::truncate_at_width(w)`, then `painter.layout_job(job)` and `painter.galley(pos, galley, color)`.
- **Agent checks of egui menus in a real window.** bevy_egui reads the pointer from `WindowEvent` messages, so a harness can click: write `WindowEvent::CursorMoved(CursorMoved { window, position, delta: None })`, then `WindowEvent::MouseButtonInput` pressed and released, in logical pixels. Typing is `KeyboardInput` with `logical_key: Key::Character(…)`; a space must be `Key::Space`.
- **Math.** `Quat::angle_between` can't tell rotations less than about 7e-4 rad apart from equal in `f32`: its `acos` of a dot product near 1 loses precision.

## Found in step 20

- **Serializing input.** `KeyCode` and `MouseButton` implement serde only with Bevy's `serialize` feature, which the workspace now enables. They serialize as their variant names: `KeyW`, `Left`, `Other(9)`.
- **Window size and mode.**
  - `WindowResolution::new(w, h)` and `set_physical_resolution(w, h)` take physical pixels; `set(w, h)` takes logical ones.
  - When it creates the window, bevy_winit reads the resolution's size as logical and scales it by the screen's factor (`set_scale_factor_and_apply_to_physical_size`). On a scaled screen, the window opens larger than the physical size asked for.
  - `WindowMode::BorderlessFullscreen(MonitorSelection::Current)`. While fullscreen, `Window::resolution` reports the screen's size.
  - Leaving fullscreen on KDE Wayland, the compositor restores the size from before after a resize asked for in the same frame. Ask again once the window reports the restored size.
  - Monitors are entities: `Query<&Monitor, With<PrimaryMonitor>>`, with `physical_width` and `physical_height`.
- **Using up input.** `ButtonInput::get_just_pressed()` lists the frame's presses, and `clear_just_pressed` hides one from later systems. A system ordered `.after(InputSystems).before(InputPolicySystems)` sees every press first.
- **egui modals and the mouse.** egui hit-tests a press against the previous frame's layout. A press that closes a modal in `PreUpdate` therefore still lands on the modal, and its release clicks nothing under it. Checked in the real window: a click over a button behind a listening prompt didn't press it.
- **egui 0.36.** `egui::ComboBox::from_id_salt(id).selected_text(…).width(w).show_ui(ui, …)`; `Slider::logarithmic(true)`; `Button::selected(bool)` highlights a button; `ui.visuals().warn_fg_color`.
- **RON** (0.12). `ron::value::RawValue` defers parsing one value: deserialize `Option<Box<RawValue>>`, then `raw.into_rust::<T>()`. A plain `Option<T>` field expects `Some(…)` in the text, so parse with `ron::Options::default().with_default_extension(Extensions::IMPLICIT_SOME)`. `PrettyConfig::new().depth_limit(2)` keeps each binding on one line.

## Found in step 21

- **glam's `BVec3`** can't be indexed: `blocked.test(axis)` reads one axis.
- **Changing a component only when its value changes.** `Mut::bypass_change_detection()` gives the value without marking it changed. Call `set_changed()` after an actual change. `move_player` sets `Projection`'s field of view this way every frame.
- **Agent checks in a real window.** A harness in `PreUpdate` that sets `Window::focused = true` before the input policy runs keeps gameplay input on in a window without focus.
- **Mutation testing with cargo.** Cargo decides what to rebuild by modification time. Restoring a mutated file from a backup copied before the mutation gives it an older time than the last build, so cargo keeps the mutated build. Touch the file after restoring it.

## Found in step 26

- **A screenshot needs frames after it.** `Screenshot::primary_window()` is read back over the next frames. A harness that writes `AppExit` on the frame it spawns one loses the file, so wait a second before quitting.

## Found in step 28

- **Render layers.** `bevy::camera::visibility::RenderLayers` on a camera picks what it draws; entities without one are on layer 0. A `DirectionalLight` lights only cameras whose layers intersect its own, so a scene on another layer needs a light on that layer. Gizmos default to layer 0.
- **There is no far plane.** `PerspectiveProjection` builds an infinite reverse-Z projection, so `far` clips nothing: anything in view is drawn, however distant. Keep separate scenes apart with render layers, not distance.
- **A mesh's first appearance can lag.** Bevy prepares the pipelines that draw a mesh the first time a camera sees it, which can take most of a second in a development build. A new kind of mesh or material that appears suddenly, as the globe does at takeoff, shows a frame of nothing until then. A copy far too small to see, kept in front of the camera beforehand, gets them ready.
- **Fog and clear colour.** `DistanceFog` on a camera takes `FogFalloff::Linear { start, end }`; `directional_light_color: Color::NONE` turns off its glow towards the sun. `Camera::clear_color` takes `ClearColorConfig::Custom(color)` to override `ClearColor`. Neither `ClearColorConfig` nor `FogFalloff` implements `PartialEq`, so compare with `matches!`.
- **Optional groups of parameters.** `Option<(Single<&A>, Res<B>)>` is a system parameter: `Some` only when every part of it is there.

## Found in step 40

- **egui zoom.** `ctx.set_zoom_factor(z)` takes effect at the start of egui's next pass; `ctx.zoom_factor()` reports the old value until then. egui multiplies bevy_egui's `native_pixels_per_point` (the window's scale factor) by it, so `viewport_rect()` is the window's logical size divided by the zoom. bevy_egui divides pointer positions by the context's zoom (`EguiZoomFactor`, read in `PreUpdate`), and egui rescales the screen rect itself on a change, so nothing else needs adjusting.
- **Keyboard zoom.** egui's `Options::zoom_with_keyboard` defaults to `true` (Ctrl + `+`/`-`/`0`). Turn it off in `ctx.options_mut` when the game owns the zoom.

## Found in step 41

- **Focus keys in egui 0.36.** Tab and the arrow keys move focus when the pass begins, from the raw input, before any widget runs, so `consume_key` can't stop them. A `TextEdit` keeps the arrows by default (its `EventFilter`), but Tab still moves focus unless the field has `.lock_focus(true)`. A single-line field doesn't insert a tab even then. Consume Up, Down or Tab before drawing the field so it doesn't also move its text cursor.
- **Clicks elsewhere.** A click anywhere but the focused widget surrenders its focus while that widget is drawn (`SurrenderFocusOn::Clicks`). A popup under a text field should decide to show from `ui.memory(|m| m.has_focus(id))` read before the field, or the click that chooses from it never lands.
- **A focused widget that isn't drawn** loses focus at the end of that pass, so a closed panel's field takes no keys from before it reopens.
- **Moving a field's text cursor.** `TextEdit::load_state(ctx, id)`, then `state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(chars))))` and `state.store(ctx, id)`.
- **Layout inside a resizable `Window`.** `egui::Panel::bottom(id).frame(Frame::NONE).show(ui, …)` for a fixed bottom row, then `CentralPanel::no_frame().show(ui, …)` for a `ScrollArea` filling the rest. A window drawn without `.anchor` can be moved, and egui remembers its rectangle in the context's memory. Each World's camera spawns with `PrimaryEguiContext`, which requires a new `EguiContext`, so that memory lasts for one World.
- **Agent checks.** `Window::new(title)` keys its area by `Id::new(title.text())`, which is an `Option<Cow<str>>`: read its rectangle with `memory.area_rect(Id::new(Some(Cow::Borrowed(title))))`. Move the pointer over a window's edge or corner a frame before pressing, as a real mouse does: a press written on the same frame as the move didn't start a resize.

## Found in step 46

- **Overriding `StandardMaterial`'s vertex shader.** `ExtendedMaterial<StandardMaterial, E>` with `MaterialExtension::vertex_shader` replaces the forward pass's vertex shader, and `prepass_vertex_shader` the prepass's, which also draws an opaque material's shadows. Start from `bevy_pbr`'s own entry points, `src/render/mesh.wesl` and `src/prepass/prepass.wesl` under `~/.cargo/registry/src/*/bevy_pbr-0.20.1/`. Run the input through `decompress_vertex` as they do: 0.20 can compress vertex attributes (`Mesh::compressed_mesh`, opt-in).
- **One file for both passes.** Guard each `@vertex fn vertex` with `@if(PREPASS_PIPELINE)` and `@else`, which works on whole functions, and import `Vertex`, `VertexOutput` and `decompress_vertex` from `bevy_pbr::prepass::io` or `bevy_pbr::render::forward_io` the same way: `@if(PREPASS_PIPELINE) import …; @else import …;`. The material's group is `constants::MATERIAL_BIND_GROUP`.
- **A custom prepass shader gets the material in the shadow pass.** Opaque meshes normally draw shadows and the depth prepass "depth only", with an empty material bind group (`is_depth_only_opaque_prepass`). A material with a prepass shader of its own (`prepass_reads_material()`) has its bind group bound there too, so its uniforms reach them.
- **`globals` in the prepass.** In the forward pass it is `bevy_pbr::render::mesh_view_bindings::globals`, at `@group(0) @binding(11)`. The prepass binds the same buffer at binding 1 of its view group, but `bevy_pbr` declares no variable for it there: declare `@group(0) @binding(1) var<uniform> globals: Globals;` (`import bevy_render::globals::Globals;`) under `@if(PREPASS_PIPELINE)`. `globals.time` is `Time::elapsed_secs_wrapped()` of the clock `Res<Time>` reads in `Update`, so a time set from `Update` lines up with it.
- **A custom vertex attribute beside the standard ones.** In `MaterialExtension::specialize`, the base pipeline has already filled `descriptor.vertex.buffers[0]` from the mesh's one interleaved buffer. `layout.0.get_layout(&[ATTRIBUTE.at_shader_location(8)])?` gives the attribute's offset in that same buffer: extend `buffers[0].attributes` with its `attributes`. `bevy_pbr` uses locations 0–7 in both passes, so 8 is free. `specialize` runs for the prepass pipelines too. In WGSL, take it as a second entry-point parameter, `fn vertex(vertex_in: Vertex, @location(8) previous_y: f32)`, rather than a struct of your own.
- **Headless tests.** `MaterialPlugin::<M>` builds without a renderer: it registers the asset and a few `PostUpdate` systems, and touches the render app only when there is one.
- **One material per entity.** An `ExtendedMaterial` whose extension doesn't declare bindless isn't bindless, so each Chunk's own Liquid and Magma material is a bind group of its own. `Assets::get_mut` returns an `AssetMut` guard, which marks the asset changed.
- **Moving vertices stretch their texture.** UVs are fixed per vertex, so a side face whose top edge glides squeezes or stretches the atlas tile into vertical stripes. `liquid.wesl` shifts a side face's `uv.y` by the distance its vertex moved (a tile is one atlas row, `1 / ATLAS_ROWS`), in the forward pass only, and leaves the flat-colour row alone. It depends on the atlas layout in `fluids.rs`.
- **First appearance.** The step-28 lag before a new pipeline draws applies to the Magma material too: the first Magma seen in a session shows its glow and shadow a few frames before its body.
- **Agent checks of motion.** Saving a `Screenshot` every frame for a few seconds (at about 25 frames per second in a development build) and counting the frames that differ from the one before tells smooth motion from 5 Hz steps. A body with `MoveMode::Fly` and a camera aimed by setting `Transform::look_at` (the player's look reads its rotation) give a clear view of a test scene in open sky.

## Found in step 47

- **A mesh the vertex shader widens needs its own bounds.** Bevy computes a mesh's `Aabb` from its vertex positions, so rain, whose quads are built on their axis and widened towards the camera in `rain.wesl`, was culled while half a streak was still on screen. Insert an `Aabb` padded by half the widest streak (`MeshAabb::get_aabb` plus the padding) with `NoAutoAabb`, so Bevy doesn't replace it. That keeps frustum culling for the many rain Chunks underground, where `NoFrustumCulling` would draw them all.
- **Blend materials have no prepass.** A material with `AlphaMode::Blend` is drawn only in the forward pass, so its extension needs a forward vertex shader only (`rain.wesl` has no `@if(PREPASS_PIPELINE)` half). Add `NotShadowCaster` so it casts no shadow either.
- **An extension with no fields.** `#[derive(Asset, AsBindGroup, Reflect, Clone, Debug, Default)] struct RainStreaks {}` works as a `MaterialExtension` that only swaps the vertex shader and adds a vertex attribute.
- **Different wrapping per axis.** `assets.load_builder().with_settings(|s: &mut ImageLoaderSettings| …).load(path)` sets `s.sampler = ImageSampler::Descriptor(…)`, and `ImageSamplerDescriptor { address_mode_u: ClampToEdge, address_mode_v: Repeat, ..ImageSamplerDescriptor::nearest() }` keeps the four density bands of `rain.png` apart across u while the streaks scroll endlessly down v.

## Found in step 49

- **Unlit materials don't glow.** A `StandardMaterial` with `unlit: true` ignores `emissive` and `emissive_texture`, so the glowing swirls use a lit material, as Magma rain does.
- **Drawing order of Blend meshes.** Bevy sorts them back to front by the view depth of their `Aabb`'s centre, shifted by the material's `depth_bias`: a larger bias draws later, over other translucent meshes.
- **A mesh with nothing to draw.** Bevy warns about a mesh that "contains no vertices", so take the entity's `Mesh3d` away instead.
- **Taking `Mesh3d` away loses the material.** The render world forgets the entity's material when its `Mesh3d` goes (`late_sweep_material_instances`). It takes the material up again only when `MeshMaterial3d` or `ViewVisibility` changes, so an entity given its `Mesh3d` back draws nothing. Insert `MeshMaterial3d` again with it.
- **A mesh rebuilt every frame.** A mesh used only by the render world (`RenderAssetUsages::RENDER_WORLD`) can be replaced each frame with `Assets::insert(&handle, mesh)` on a handle from `Assets::reserve_handle`.

## Found in step 50

- **3D textures in `AsBindGroup`.** `#[texture(0, dimension = "3d")]` with `#[sampler(1)]` on a `Handle<Image>` binds a `texture_3d<f32>`. Build the image with `Image::new(Extent3d { width, height, depth_or_array_layers }, TextureDimension::D3, …)`; its bytes go x fastest, then y, then z. Set `image.sampler = ImageSampler::Descriptor(…)` for linear filtering and `ClampToEdge` on all three axes. Inside a loop that can exit early, sample with `textureSampleLevel`: `textureSample` needs uniform control flow.
- **Reading prepass depth in a `Material`.**
  - The camera needs `bevy::core_pipeline::prepass::DepthPrepass`. The mesh pipeline then defines `DEPTH_PREPASS`, and `MULTISAMPLED` too under the default `Msaa::Sample4`.
  - `@if(DEPTH_PREPASS) import bevy_pbr::prepass::utils::prepass_depth;`, then `prepass_depth(in.position, 0u)` reads sample 0 either way.
  - The prepass draws into a texture of its own, which is copied into the main pass's depth afterwards, so a forward material can read it while the main pass tests against its copy.
  - Only opaque and alpha-mask meshes are in it. Translucent liquid and rain aren't, so clouds pass behind them.
  - Back to world space: `position_ndc_to_world(vec3(uv_to_ndc(frag_coord_to_uv(in.position.xy)), depth))`, from `bevy_pbr::render::view_transformations`.
- **`CompareFunction::Always` with reversed Z.** In `Material::specialize`, `descriptor.depth_stencil`'s `depth_compare` and `depth_write_enabled` are `Option`s in 0.20: set `Some(CompareFunction::Always)` and `Some(false)`. Reversed Z puts NDC depth 1 at the near plane and 0 at infinity, so a prepass depth of 0 is the sky. With `cull_mode = Some(Face::Front)`, a box shades each pixel exactly once, from outside or inside.
- **The model matrix in a fragment shader.** 0.20's mesh pipeline always defines `VERTEX_OUTPUT_INSTANCE_INDEX`, so `mesh_functions::get_world_from_local(in.instance_index)` works there: the clouds find their box's corner from it, and a seam move needs no material change.
- **Tone mapping in a custom fragment shader.** Without HDR, every `StandardMaterial` tone-maps in its own fragment shader (`TONEMAP_IN_SHADER`). A material with its own fragment shader must do the same, or it shows brighter than the rest: `@if(TONEMAP_IN_SHADER) import bevy_core_pipeline::tonemapping::tone_mapping;`, applied to colour that isn't premultiplied, as `pbr_functions` does.
- **A premultiplied material** draws in the forward pass only. `Material::enable_prepass() -> false` and `enable_shadows() -> false` skip the pipelines it never uses.
- **A new texture for a material.** Add a new `Image` and set it on the material through `Assets::get_mut`, which marks the material changed, so its bind group is rebuilt.
- **WGSL operator precedence.** WGSL gives `^`, `&` and `|` no precedence against `*` or `+`: `a * b ^ c * d` is a parse error ("unexpected token `^`"), reported only when the pipeline compiles at runtime. Parenthesise every product. A shader that fails to compile draws nothing and logs one `failed to process shader` error; with `file_watcher`, fixing the file recompiles it in the running game.
- **Gas changes every Tick.** Gas flow touches nearly every Chunk in the Active Region each Tick, so each cloud there is rebuilt about five times a second while the clock runs. That costs the frame little, since the building is off the main thread: on this laptop, clouds cost about 2 ms either way.
- **Agent checks: a screenshot shows the frame it is requested in.** A change made in the same `Update` (turning an effect off, removing `DepthPrepass`) already shows in it. Change things on one frame, and take the screenshot on a later one.

## Found in step 51

- **One image bound twice.** A material may name the same `Handle<Image>` in two of its textures: a still cloud's `previous` is its `density`, with nothing extra uploaded.
- **Agent checks of clouds.**
  - Steam turns into Water below 372 K, so a test scene of Steam at 300 K shows no cloud at all. Make it 500 K, its walls too. CO₂ draws dark grey and is hard to see against Granite; white Steam against the sky shows best.
  - A Chunk of nothing but Vacuum never enters `WorldView`, so a saved player in an all-Vacuum sky waits to spawn for ever. Put one solid Cell in each such Chunk.
  - To see which way a shader goes, return a colour from each of its `discard` branches for one run. Clouds that seemed missing were there, only faint.
  - A real mouse over the window still turns the view. Zero `AccumulatedMouseMotion::delta` in `PreUpdate`, after `InputSystems`.
- **Frame times and vsync.** With vsync, every frame takes the display's interval (6.94 ms at 144 Hz), whatever is drawn. Measure with `Window { present_mode: PresentMode::AutoNoVsync, .. }`.
- **Two checkouts must not share a target folder.** Cargo names a workspace's artifacts by a hash that leaves out the path, so building an older commit's worktree into this `CARGO_TARGET_DIR` overwrote this checkout's game crate, and cargo then called it fresh. Touch the changed sources to rebuild it. A separate target folder, even a copy-on-write clone of this one, rebuilds Bevy from scratch: 19 minutes here.

## Found in step 52

- **Distance fog in a custom material.** A camera with `DistanceFog` makes the mesh pipeline define `DISTANCE_FOG`, even at density 0, and binds the fog at `bevy_pbr::render::mesh_view_bindings::fog`. `apply_fog` lives in `bevy_pbr::pbr_functions`, which also imports `StandardMaterial`'s own bindings. `clouds.wesl` instead calls the formulas in `bevy_pbr::render::fog` (`linear_fog`, `exponential_fog`, …) by `fog.mode` (`mesh_view_types::FOG_MODE_*`), with no scattering, all under `@if(DISTANCE_FOG)`. `StandardMaterial` fogs before tone mapping and premultiplying alpha, so a premultiplied material divides by alpha first.
- **Fog doesn't reach the clear colour.** The sky behind everything keeps its colour however thick the fog, and the sun disc and stars (`fog_enabled: false`) aren't fogged either.
- **`DistanceFog` has no `PartialEq`** (nor has `FogFalloff`). Keep the look it was built from, and write the component only when that changes.
- **Clippy's `approx_constant`** rejects a literal close to a `std` constant, such as 2.3026 for −ln 0.1. Use `std::f32::consts::LN_10`.
- **Agent checks without touching the player's saves.** With `XDG_DATA_HOME` and `XDG_CONFIG_HOME` set to a scratch folder, a harness that writes `MenuAction::NewGame { mode: GameMode::Sandbox, name, seed: Some(…) }` a few seconds after start opens a throwaway World there. `SimCommand::Pause`, then `SimCommand::Edit(Edit::Place { … })`, stages fluids that stay put. Setting `Player`'s body (in `MoveMode::Fly`) and the camera's `Transform` each frame, before `PlayerSystems`, holds the view.

## Found in step 53

- **What dominated the cost: the cloud raymarch, on the GPU.**
  - The setup: 1920 × 1080 on the GTX 1650, with a waterfall, a Steam plume and a CO₂ pocket in view. With every effect on, the mean frame (15.4 ms) was 0.1 ms below the step 44 build's.
  - `clouds 0` saves 2.5 ms, and `cloud_distance 32` 2.3 ms. Both scale with the volumes in reach: 46 at 64 m, 12 at 32 m.
  - Glide, rain, slopes, swirls and view fog each move the mean by 0.4 ms or less, within the spread between runs. `DepthPrepass` costs about 0.1 ms.
  - Step 44's tinted Steam faces, meshed every Tick, cost about what the clouds cost now, and made frames over 16.7 ms twice as common.
- **The worst case is a faint gas filling the reach.** With the eyes in any gas but Oxygen, Oxygen fills every volume in reach. At tint 0.005 or 0.001, transmittance never falls to 0.01, so no ray ends early: every pixel marches the whole reach.
  - That makes frames 68 ms at 64 m and 47 ms at 32 m, against 13.6 ms with clouds off.
  - The listed cuts can't fix this. Breaking off a march once the view fog has hidden what lies beyond, or once a gas is too faint to show, could.
- **Judge fog density by eye, not by its fraction.** The exponential fog of 1.58 kg of Oxygen at tint 0.005 should hide about 17% of a hillside 50 m away. It took the hillside from (58, 52, 47) to (142, 149, 157), close to the fully fogged colour. The sky behind isn't fogged, so the hills read as a pale wall. Oxygen now ships at 0.001.
- **An unlit cloud can't darken shade.** Clouds draw in the gas's colour × daylight, unlit. CO₂'s 0.1 grey is brighter than shaded Granite, so a CO₂ pocket in shade lightens it slightly. A higher tint only adds more of that grey; only a darker colour reads as dark.
- **Agent checks: measuring frame time.**
  - `Window { present_mode: PresentMode::AutoNoVsync, focused: false, .. }`: bevy_winit passes `focused` to `with_active`, so the window asks not to take focus when it opens.
  - Should it get focus anyway, a `PostUpdate` system that puts `CursorOptions` back to `CursorGrabMode::None` and `visible: true` keeps the input policy from capturing the mouse.
  - `WinitSettings::continuous()` keeps an unfocused window at full rate. `WinitSettings::game()` drops it to 60 Hz.
- **Agent checks: a busy scene loads slowly.** A scene that overloads the simulation (Ticks of 175–425 ms) fills render distance at about 4 Chunks a second, and is still filling 40 s after spawn. Compare screenshots taken at the same time after the scene is built: an early one lacks the far hills.
- **Agent checks: frames over 16.7 ms are a noisy count** when the mean sits near 15 ms. The same build gave 73 to 165 per 10 s. Take at least three runs. Drop a run whose median frame is over 2 ms above its configuration's: the whole distribution shifts when something else loads the laptop.
- **Building an older commit.** Build its worktree with `--target-dir` set to this checkout's target folder, and copy its binary out straight away. Then `find src crates/*/src -name '*.rs' -exec touch {} +` here and rebuild, about a minute in all. While `Cargo.lock` is unchanged both binaries use the same `libbevy_dylib.so`. Run each with `LD_LIBRARY_PATH`, and `BEVY_ASSET_ROOT` pointing at its own checkout, so it reads its own shaders and Element table.

## Found in step 54

- **A gram of another gas keeps a volume on the full march.** Faintness is decided per volume, over every texel now and a Tick ago, padding included. One Cell of Steam at 1 g is 0.0072 opaque per metre, over 3 times the faint limit. With the eyes in CO₂ in step 53's scene, the Steam plume had spread into most volumes above ground, and Hydrogen cave pockets into some below. Only 32 of 76 volumes were faint, and the full ones still march their Oxygen at 0.5 m with billows, never stopping early: 56 ms a frame, down from 72. Without the plume, 22.6 ms.
- **Clouds beyond the view fog.** Stopping clouds where the eyes' fog leaves 2% (−ln 0.02 ÷ its density, 44 m in one atmosphere of CO₂) cut the volumes in reach from 76 to 42 and saved another 7.7 ms, with no visible change. Lengthening the faint step from 4 to 8 m saved nothing: the faint volumes weren't what cost.
- **A per-material uniform to branch on.** `#[uniform(8)] march: Vec4` on `CloudMaterial`, set beside `glide` in `finish_building`, is the same for every fragment of a draw. Branching on it in the shader keeps control flow uniform, so the samples inside the branch needed no change.
- **Agent checks: running a development binary outside `cargo run`.** With Bevy's `dynamic_linking` the binary also needs Rust's own `libstd-*.so`. Put `$(rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/lib` on `LD_LIBRARY_PATH` beside `target/debug/deps`.
- **Agent checks: one binary for two code paths.** A temporary environment variable that switches a path off (here the fog's reach) gives an A/B pair from one build, with no second worktree or rebuild. Remove it with the harness.
- **Agent checks: a harness outside `render` can't see its private modules.** `render::clouds` isn't public. `render` re-exports `CloudVolume`, which is enough to count volumes, but whether a volume is faint lives in its private material. Counting those took a temporary system inside `clouds.rs`, logging every 2 s. It reads every Cell of the full volumes, so leave it out of timed runs.
- **Agent checks: a scene without its plume.** Leaving the hot Water out of step 53's scene isolates what Oxygen alone costs. Comparing the two told the faint path's saving apart from what the Steam-bearing volumes still cost.

## Found in step 55

- **`cloud_distance 16` fades clouds right from the camera.** `clouds.wesl` fades clouds over the last `CLOUD_FADE_M` (16 m) via `1 − smoothstep(params.y - params.z, params.y, t)`. When `cloud_distance` is at its minimum of 16 m, `params.y - params.z == 0`, so clouds start fading immediately from `t = 0` and a pocket 10–14 m away loses about 80% of its opacity (+3 RGB levels instead of +15). Use `cloud_distance 32` (fade from 16 to 32 m) when checking a close-up cloud at full strength.
- **Hybrid graphics and browser load during frame-time runs.** Under `prime-run`, frames rendered on the GTX 1650 still present through the Intel iGPU (`i915` / `kwin_wayland`). A busy browser tab on the iGPU/CPU doubled even `clouds 0` frame times (from 13–14 ms to 24–30 ms) while leaving GTX 1650 utilization near 30%. Watching `clouds 0` medians and load average catches this immediately; re-running on an idle machine gave 18/18 clean runs with 0 discarded.
- **Rebuilding on either `Elements` or `AtmosphereLook`.** `resource_exists_and_changed::<Elements>.or_else(resource_changed::<AtmosphereLook>)` triggers `use_cloud_looks` on both hot-reloaded tables and Atmosphere changes; comparing `*volumes.looks != looks` avoids redundant rebuilds when the resolved looks match (for instance on the first frame after `set_up_clouds`).

## Threads and tasks

- On this 8-thread laptop, Bevy's defaults are 4 compute threads, 2 async-compute threads and 2 IO threads. The sim runs on its own thread (ADR 0003) with its own sized pool (step 08), so leave Bevy's pools at their defaults unless you have a measurement that says otherwise.
- For off-frame work, use `AsyncComputeTaskPool::get().spawn(async move { … })`, then poll the result with `bevy::tasks::futures::check_ready(&mut task)`.

## Running on this laptop

- It has hybrid graphics (Intel plus a GTX 1650). If the adapter Bevy logs at startup is the Intel GPU, run with `prime-run cargo run`, or set `WGPU_ADAPTER_NAME` to force the NVIDIA one.
- Hot reload of assets needs Bevy's `file_watcher` feature, which the default `dev` feature turns on (step 15). Build a release with `--no-default-features`.
