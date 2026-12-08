# Step 44 · Make the Hotbar the first nine Inventory slots

Read [shared conventions](CONVENTIONS.md), the [Bevy version notes](BEVY-0.20-NOTES.md) and [ADR 0005](../adr/0005-world-saves-store-chunk-overrides.md) (World saves). The terms are **Inventory** and **Hotbar** in [CONTEXT.md](../../CONTEXT.md), already updated for this step. Index: [Phase 4 follow-ups](README.md#phase-4-follow-ups).

**Prerequisites**: steps 36, 37 and 39 (the inventory, controls and interface this step changes). It doesn't depend on steps 40–43.

## Goal

In Survival the Hotbar works as in Minecraft. Keys 1–9 select Inventory slots 1–9 (indices 0–8), and the inventory screen shows three storage rows (slots 10–36) above the hotbar row. A stack lives in exactly one slot: moving Dirt from a hotbar slot into storage takes it off its key, and no two keys can name the same stack.

Clicking a stack picks it up. Clicking a slot drops it there:
- an empty slot takes it;
- a stack of the same Element merges with it, with Mass-weighted temperature;
- a stack of another Element swaps with it.

Clicking outside the slots, or closing the window, returns the stack to where it came from. Shift+click moves a stack between the hotbar and storage. Hovering a slot and pressing 1–9 swaps that slot with the hotbar slot. Each in-play hotbar slot shows its stack's Mass in units that fit ("500 g", "1.43 kg", "2.7 t").

Saves move to format revision 8. Revision 6–7 saves keep every stack in its slot and drop their old key bindings. The Sandbox hotbar and palette are unchanged. Splitting stacks (right-click) and a Mass cap per stack are deferred.

## Starting point

- [crates/sim/src/inventory.rs](../../crates/sim/src/inventory.rs).
  - `Inventory { slots: [Option<Cell>; 36], hotbar: [u8; 9], selected: u8, grams: u32 }`. Here `hotbar[i]` is the slot that key `i + 1` names, which is how two keys can name one stack.
  - `swap_slots` swaps two stacks and rewrites `hotbar` so each key follows its material.
  - `dig` merges into the first slot holding the same Element, else the first empty slot, in index order.
  - `place` reads `slots[hotbar[selected]]`.
- [src/sim_bridge.rs](../../src/sim_bridge.rs).
  - Commands: `SimCommand::SelectHotbar { life, selected }`, `SwapCarried { life, source, destination }` and `SelectCarried { life, selected, slot, grams }` (binds a key to a slot and sets the placement Mass). `SimThread::handle` applies each one only when `life` matches and the World isn't frozen.
  - Updates: `SimUpdate::Inventory` and `SimUpdate::CarriedSelection { selected, slot, grams }`, which `receive_updates` writes into `SimReport::survival`.
  - `PlaceCarried` reads `inv.hotbar[inv.selected]`.
- [src/tools/survival.rs](../../src/tools/survival.rs), `inventory_window`.
  - The slot rows are drawn in index order (0–35).
  - `HeldStack(Option<(life, slot)>)` is a client-side reference to the picked-up slot. The stack never leaves its slot in the simulation, and a second click sends `SwapCarried`.
  - Hotbar squares, or a hotbar key while the window is open, *bind* the held stack to that key.
  - A `DragValue` sets the placement Mass, and `SelectCarried` sends every change.
- [src/tools/mod.rs](../../src/tools/mod.rs): `choose_slot` sends `SelectHotbar` on keys 1–9 in Survival. `hotbar_window` draws the passive in-play hotbar, or the inventory window when it has input.
- [src/tools/slots.rs](../../src/tools/slots.rs): `slot(ui, cell, elements, key, selected, size)` draws one square, with its key digit in monospace at the bottom-left. Sandbox's [src/tools/palette.rs](../../src/tools/palette.rs) also calls it.
- [src/readout.rs](../../src/readout.rs): the crosshair note reads `inv.slots[inv.hotbar[inv.selected]]`. `format_mass` already gives "999 g", "1.43 kg", "1,000 kg" and "2.7 t".
- [src/saves/format.rs](../../src/saves/format.rs).
  - `FORMAT = 7`. From revision 6 the Survival body ends with 36 inventory Cells, the 9 hotbar indices, `selected` (u8) and `grams` (u32).
  - Loading rejects any index ≥ 36, `selected ≥ 9` and `grams == 0`.
- Tests:
  - [crates/sim/tests/inventory.rs](../../crates/sim/tests/inventory.rs): `swapping_stacks_keeps_all_shortcuts_with_their_material` asserts the old binding behaviour.
  - [tests/world_store.rs](../../tests/world_store.rs): `a_survival_save_keeps_vitals_breath_timing_and_a_held_breath` sets `hotbar[8] = 35`. `a_revision_four_survival_world_loads_…` shows how a fixture in `tests/fixtures/` is loaded.

Files to modify: `crates/sim/src/inventory.rs`, `crates/sim/src/lib.rs`, `src/sim_bridge.rs`, `src/tools/survival.rs`, `src/tools/mod.rs`, `src/tools/slots.rs`, `src/tools/palette.rs` (new argument only), `src/readout.rs`, `src/saves/format.rs`, `crates/sim/tests/inventory.rs`, `tests/world_store.rs`.
Files to create: `tests/fixtures/wrapped-survival-v7.bin`.

## Design

0. **Record a revision 7 fixture first**, before changing any code. With the current build, add a throwaway test in `tests/world_store.rs`. It saves a Survival World like `a_survival_save_keeps_…` does, with:
   - `slots[0]` Dirt 4,500 g at 290 K and `slots[35]` Granite 7,000 g at 301.15 K;
   - `hotbar[0] = 35` and `hotbar[8] = 35` (two keys naming one stack, the reported bug);
   - `selected = 8`, `grams = 3_000`.

   Copy the written file to `tests/fixtures/wrapped-survival-v7.bin`, then delete the throwaway test.

1. **The model** (`crates/sim/src/inventory.rs`). Remove `hotbar`. Export the new items from `crates/sim/src/lib.rs`.

   ```rust
   /// Slots 0–8 are the Hotbar; 9–35 are storage.
   pub const HOTBAR_SLOTS: u8 = 9;
   pub const INVENTORY_SLOTS: u8 = 36;

   #[derive(Clone, Copy, Debug, PartialEq)]
   pub struct Inventory {
       pub slots: [Option<Cell>; 36],
       /// The Hotbar slot keys 1–9 last selected: 0–8.
       pub selected: u8,
       /// Grams to place from the selected stack.
       pub grams: u32,
   }

   /// One change the player makes in the inventory screen. Each either applies whole or changes
   /// nothing.
   #[derive(Clone, Copy, Debug, PartialEq, Eq)]
   pub enum Arrangement {
       /// The stack picked up at `source` is put down on `destination`: into an empty slot, merged
       /// into a stack of the same Element, or swapped with any other.
       Drop { source: u8, destination: u8 },
       /// Shift+click: from the Hotbar into storage, or from storage into the Hotbar. It goes to the
       /// first stack of its Element there that can take all of it, else the first empty slot.
       QuickMove { slot: u8 },
       /// A Hotbar key pressed over `slot`: it swaps with Hotbar slot `key` (0–8).
       SwapWithHotbar { slot: u8, key: u8 },
   }

   impl Inventory {
       /// The stack keys 1–9 have selected, if that slot holds one.
       pub fn selected_stack(&self) -> Option<Cell> {
           self.slots[usize::from(self.selected)]
       }

       /// Applies `arrangement`. Returns false, changing nothing, for an index out of range, an
       /// empty source, a Drop onto its own slot, a QuickMove with no room, or a merge whose Mass
       /// would overflow `u32`.
       pub fn arrange(&mut self, arrangement: Arrangement) -> bool { … }
   }
   ```

   - Merges reuse the Mass-weighted temperature `dig` already computes. Factor it into one private `merge(a: Cell, b: Cell) -> Option<Cell>` that both use.
   - `place` uses `selected_stack()` and takes the placed grams from `slots[selected]`.
   - `dig` keeps its search order, which is now Hotbar first, then storage.
   - Delete `swap_slots`.

2. **Commands** (`src/sim_bridge.rs`).

   | Command or update | Change |
   |---|---|
   | `SimCommand::SwapCarried` | Replaced by `ArrangeInventory { life, arrangement: sim::Arrangement }` |
   | `SimCommand::SelectCarried` | Replaced by `PlacementMass { life, grams }` |
   | `SimCommand::SelectHotbar` | Unchanged |
   | `SimUpdate::CarriedSelection` | Replaced by `Selection { selected, grams }` |

   - **`ArrangeInventory`**: in `SimThread::handle`, when not frozen and `life` matches, call `arrange` and send `SimUpdate::Inventory` if it changed anything. After the change, clamp `grams` to the selected stack, as `SelectHotbar` does now.
   - **`PlacementMass`**: clamp `grams` to 1 ..= min(stack Mass, `full_cell_grams()`) of the selected stack, then send `SimUpdate::Selection`.
   - **`SelectHotbar`**: keeps its clamping, reading `slots[selected]`, and sends `SimUpdate::Selection`.
   - **`PlaceCarried`**: reads `inv.selected_stack()`.
   - **`receive_updates`**: copies `selected` and `grams` from `SimUpdate::Selection`.

3. **Inventory screen** (`inventory_window` in `src/tools/survival.rs`). Lay it out top to bottom:
   - the occupancy label;
   - three rows of storage (slots 9–17, 18–26 and 27–35);
   - a gap and a "Hotbar" label;
   - the hotbar row (slots 0–8) with key digits;
   - the selected stack's name, Mass and placement `DragValue`.

   Keep `HeldStack` as a client-side reference (the stack stays in its slot until the drop is sent). Clicks:

   ```rust
   // on a slot square at `index`, inventory open:
   let shift = ui.input(|i| i.modifiers.shift);
   match held.0.take() {
       Some((_, source)) if source != index => send(Arrangement::Drop { source, destination: index }),
       Some(_) => {}                                         // dropped back where it came from
       None if shift && cell.is_some() => send(Arrangement::QuickMove { slot: index }),
       None if cell.is_some() => held.0 = Some((state.life, index)),
       None => {}
   }
   // a Hotbar key pressed with the window open:
   //   pointer over a slot square → send(Arrangement::SwapWithHotbar { slot: hovered, key })
   //   otherwise                  → select that Hotbar slot (SelectHotbar), as during play
   ```

   - Remove the code that binds keys to slots.
   - Track the hovered square's index while drawing (`response.hovered()`).
   - A click outside every square, or closing the window, still clears `held.0`, so the stack stays where it was.
   - Send `PlacementMass` only when the `DragValue` changes.

4. **Mass on the in-play hotbar** (`src/tools/slots.rs`). Give `slot` a `show_mass: bool` argument. When it is true, a stack is present and the square is at least 28 points across, draw `crate::readout::format_mass(cell.mass_grams)` in monospace at 10 points, bottom-right, with a one-point paper-coloured outline for contrast. Survival passes `true` for the hotbar row, both in play and in the inventory screen. Sandbox's palette passes `false`, so the Sandbox looks as before.

5. **Readout** (`src/readout.rs`): the crosshair note reads `inv.selected_stack()`.

6. **Save format** (`src/saves/format.rs`). Set `FORMAT = 8` and rewrite body item 5 of the module comment:

   ```rust
   // writing: 36 inventory Cells, then `selected` (u8) and `grams` (u32). No hotbar indices.
   // reading, for header.format >= 6:
   let cells = reader.cells(&rules.elements)?;            // as now
   if header.format <= 7 {
       reader.take(9)?;                                   // the nine old key bindings, dropped
   }
   inventory.selected = reader.u8()?;
   inventory.grams = reader.u32()?;
   if inventory.selected >= sim::HOTBAR_SLOTS || inventory.grams == 0 {
       return Err(corrupt("invalid Inventory selection"));
   }
   ```

   A revision 7 save therefore loads with every stack in the same slot index. Slots 0–8 become the hotbar, and `selected` keeps its number.

## Tests

`crates/sim/tests/inventory.rs`, through `sim::Inventory` and `Simulation`. Run with `cargo test -p sim --test inventory`.

- **Replace** `swapping_stacks_keeps_all_shortcuts_with_their_material` with `dropping_a_stack_moves_merges_or_swaps`, starting from Granite 150 g / 300 K in slot 0:
  - `Drop { source: 0, destination: 20 }` leaves slot 0 empty and slot 20 holding it.
  - Granite 50 g / 340 K in slot 3, then `Drop { 3 → 20 }`: slot 20 holds 200 g at 310 K, i.e. (150 × 300 + 50 × 340) / 200.
  - Ice 75 g in slot 4, then `Drop { 4 → 20 }`: the two stacks swap.
- **`a_stack_moved_out_of_the_hotbar_is_no_longer_on_a_key`** (the reported bug): Dirt in slot 0, `selected = 0`, then `Drop { 0 → 1 }`. `selected_stack()` is `None`, and `place` returns false with the World unchanged. Set `selected = 1`: it places from slot 1. No sequence of `arrange` calls ever leaves one stack in two slots; check this after each step of the test.
- **`shift_click_moves_between_hotbar_and_storage`**:
  - From slot 2 it goes to the first empty storage slot (9).
  - From storage it goes into the Hotbar: it merges into the Hotbar stack of its Element if there is one, else takes the first empty Hotbar slot.
  - With the Hotbar full of other Elements, `QuickMove` from storage returns false and changes nothing.
- **`a_hotbar_key_over_a_slot_swaps_it_with_that_hotbar_slot`**: `SwapWithHotbar { slot: 30, key: 2 }` swaps slots 30 and 2. It also works when slot 30 is empty and slot 2 holds a stack.
- **`dug_matter_fills_the_hotbar_first`**:
  - Digging Granite into an empty Inventory fills slot 0, then Ice fills slot 1, then more Granite merges into slot 0.
  - With slots 0–8 all holding other Elements, a new Element goes to slot 9.
- **`invalid_arrangements_change_nothing`**: each of these returns false and leaves the Inventory equal to its copy:
  - a `Drop` from an empty slot;
  - a `Drop` onto its own slot;
  - an index of 36;
  - `key: 9`;
  - a same-Element merge of `u32::MAX` g with 1 g.
- `dig_mix_and_place_preserve_mass_and_temperature` and `a_full_stack_can_be_placed_underwater_across_a_seam` pass unchanged (they use slot 0 with `selected = 0`).

`tests/world_store.rs`. Run with `cargo test --test world_store`.

- **New `a_revision_seven_survival_world_keeps_its_stacks_in_place`**: load `fixtures/wrapped-survival-v7.bin` the way `a_revision_four_survival_world_loads_…` does. Expected:
  - `slots[0]` Dirt 4,500 g and `slots[35]` Granite 7,000 g, unchanged;
  - `selected == 8` and `grams == 3_000`;
  - `selected_stack()` is `None`, because slot 8 is empty: key 9 no longer reaches slot 36.

  Save it again and reload: it is equal, and the file's revision is 8.
- `a_survival_save_keeps_vitals_breath_timing_and_a_held_breath`: drop the `hotbar[8] = 35` line and keep the rest. The round trip still holds.

Manual checks (`cargo run`, new Survival World):

1. Dig Dirt: it appears in hotbar slot 1 with "4.5 kg" (or whatever was dug) in the corner, and key 1 selects it.
2. Open the inventory: three storage rows sit above the hotbar row. Click the Dirt, then a storage square: it leaves the hotbar, the hotbar square is empty, and key 1 places nothing ("The selected slot is empty"). Click it again, then hotbar slot 2: key 2 now selects it, and key 1 still doesn't.
3. Dig Granite into slot 1. Shift+click it: it goes to the first storage slot. Hover it and press 3: it swaps into hotbar slot 3.
4. Pick up a stack and click outside the window, or close it: the stack is where it was.
5. Save and reload: every stack is in the same slot. A World saved before this step opens with its stacks in place.
6. Open a Sandbox World: the palette and hotbar look and work as before, with no Mass labels.

## Done when

- [x] Keys 1–9 select Inventory slots 1–9, and a stack is only ever in one slot; moving it out of the hotbar takes it off its key.
- [x] Clicks move, merge and swap stacks. Shift+click and hover+digit work, and a picked-up stack returns home when dropped nowhere. (The arrangements are tested at the `sim` seam; the clicks, Shift and hover in the window still need manual checks 2–4.)
- [x] The in-play hotbar shows each stack's Mass using `format_mass`. (A label too wide for its square shrinks to as little as 7 points, and on these squares the key digit moves to the top-left. Not yet checked in the game: manual checks 1 and 6.)
- [x] Saves are revision 8. Revision 6–7 saves load with every stack in its slot.
- [x] The tests above pass; `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.
