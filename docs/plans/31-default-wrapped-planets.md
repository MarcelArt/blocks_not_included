# Step 31 · Use wrapped Planets in New Game and saves

Read [CONVENTIONS.md](CONVENTIONS.md), [BEVY-0.20-NOTES.md](BEVY-0.20-NOTES.md), [ADR 0005](../adr/0005-world-saves-store-chunk-overrides.md), and [ADR 0006](../adr/0006-playable-planets-wrap.md).

**Prerequisites** — Steps 29 and 30.

## Goal

Run `cargo run`, choose **New Game**, and start on a generated wrapped Planet. Saving and reopening a World restores its Planet, player, and Edits exactly. Older infinite-World saves are reported as incompatible.

## Implementation

1. **Make New Game open a wrapped Planet.** Wire the step 30 generator and the same bounds into `WorldStart::new_game` in `src/session.rs` and `Generation` and `SimStart` in `src/sim_bridge.rs`. Use the normal spawn search, worker startup, save-on-create, and menu in development and release. Check that the configured Active Region fits the Planet before starting the worker. Report invalid configuration through the existing menu error path. Keep the Bedrock floor solid and insulating, with no Phase Transition, when accepting rules in development.
2. **Save and restore the same geometry.** In `src/saves/{mod,format}.rs`, encode horizontal Chunk counts, Y limits, and floor protection with the saved generation inputs. Validate decoded dimensions before constructing bounds. Use those bounds to rebuild both the generator and the simulation in `WorldStart::load_game`. In `crates/sim/src/{checkpoint,simulation}.rs`, extend restore to accept bounds and validate Canonical Addresses of stored Chunks, Active Region fit, and the saved floor. Keep the player, Focus, and Active Region placement in the same continuous local frame across reload. Preserve changed Active and Dormant Chunks, including Vacuum overrides, plus the existing Tick and Settled Chunk state.
3. **Make the compatibility break explicit.** Bump the save format and generation revision. Use the existing incompatible-save path to explain that the prior format predates wrapped Planets. Leave older files byte-for-byte intact on listing and attempted load. Use the existing atomic write and failed-save paths for the new format. Keep saves tied to the same seed and generation inputs for the life of a World.
4. **Retire the prototype launch path.** Remove `--planet-prototype` and its startup branch in `src/main.rs`, `OpenPlanetPrototype` in `src/lifecycle/mod.rs`, and the prototype constructors in `src/session.rs` and `src/sim_bridge.rs`. Move any flat fixture data still used by targeted tests into test support and remove the production `PrototypePlanet` export. Move the prototype's gameplay checks to the New Game path.

## Seams and tests

- In `tests/lifecycle.rs`, use the actual New Game menu action, check its bounds and seed, make an Edit across a seam, save, close, and reopen. Check the player pose, canonical Edit, and the visible and collision neighbourhood on both sides of the seam. Check that two Worlds with the same seed start the same and evolve independently.
- In `crates/sim/tests/checkpoint.rs` and `tests/world_store.rs`, capture a seam-spanning Active Region after a full lap. Include a changed Dormant Chunk and a Vacuum override. Reload and compare the next Tick to uninterrupted play. Test invalid bounds, noncanonical saved Chunk keys, and a previous-format fixture. Check that the catalog reports incompatibility and attempted load leaves the old file intact.
- Try loading rules that make Bedrock conductive or able to change Phase. Check that New Game reports the invalid rules and an open World keeps its last accepted rules after a rejected hot reload.
- Run `cargo run`, create a World through **New Game**, and cross both seams. Save beside a landmark and reopen it through **Load Game**. Fly above the old takeoff height and descend back to the terrain. Build with `cargo build --release --no-default-features` and smoke-test the same New Game path.

## Done when

- [x] Standard development and release launches create wrapped Planets through New Game.
- [x] Save and load preserve Planet bounds, player state, and seam-spanning simulation state.
- [x] The old save format is visibly incompatible, and its files remain intact.
- [x] The prototype flag and orbital takeoff are absent from normal play.

Verified through the development and release menus with isolated save folders. The release player crossed both seams, saved at 109.49 m, descended to 13.06 m, and reopened at the same coordinates. The lifecycle tests also check the saved Edit and collision on both sides of the seam.
