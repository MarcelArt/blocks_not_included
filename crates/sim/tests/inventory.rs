mod common;
use common::*;
use sim::{Arrangement, Cell, CellPos, Element, ElementTable, Inventory, Simulation};

#[test]
fn dig_mix_and_place_preserve_mass_and_temperature() {
    let mut elements = ElementTable::new();
    let granite = elements.add(Element::new("Granite").density(2700.0));
    let mut sim = Simulation::new(elements);
    let mut inventory = Inventory::default();
    let p = CellPos::new(0, 0, 0);
    for (grams, kelvin, total) in [(9000, 293.15, 9000), (1000, 373.15, 10000)] {
        sim.set(p, cell(granite, grams, kelvin));
        assert!(inventory.dig(&mut sim, p));
        assert_eq!(sim.get(p), Cell::VACUUM);
        assert_eq!(inventory.slots[0].unwrap().mass_grams, total);
    }
    inventory.grams = 3000;
    assert!(inventory.place(&mut sim, p));
    let remainder = inventory.slots[0].unwrap();
    assert_eq!(remainder.mass_grams, 7000);
    assert!((remainder.temperature_k - 301.15).abs() < 0.01);
    assert_eq!(sim.get(p), cell(granite, 3000, remainder.temperature_k));
}

#[test]
fn only_uninterrupted_ticks_on_the_same_solid_complete_a_dig() {
    let mut elements = ElementTable::new();
    let ice = elements.add(Element::new("Ice").dig_ticks(5));
    let mut sim = Simulation::new(elements);
    let a = CellPos::new(0, 0, 0);
    let b = CellPos::new(1, 0, 0);
    for p in [a, b] {
        sim.set(p, cell(ice, 100, 260.0));
    }
    let mut inventory = Inventory::default();
    let mut hold = sim::DigHold::default();
    for target in [
        Some(a),
        Some(a),
        None,
        Some(a),
        Some(a),
        Some(b),
        Some(b),
        Some(b),
        Some(b),
    ] {
        hold.target(&sim, target);
        hold.advance(&mut sim, &mut inventory);
        assert_eq!(sim.total_mass_grams(), 200);
        assert_eq!(inventory.slots, [None; 36]);
    }
    hold.advance(&mut sim, &mut inventory);
    assert_eq!(sim.get(b), Cell::VACUUM);
    assert_eq!(sim.total_mass_grams(), 100);
    assert_eq!(inventory.slots[0], Some(cell(ice, 100, 260.0)));
}

#[test]
fn digging_takes_each_elements_own_ticks() {
    let mut elements = ElementTable::new();
    let sand = elements.add(Element::new("Sand").density(1_600.0).dig_ticks(5));
    // Left at the default of 20.
    let granite = elements.add(Element::new("Granite").density(2_700.0));
    let perlite = elements.add(Element::new("Perlite").density(2_300.0).dig_ticks(100));
    let mut sim = Simulation::new(elements);
    let pos = CellPos::new(0, 0, 0);

    for (element, ticks) in [(sand, 5), (granite, 20), (perlite, 100)] {
        sim.set(pos, cell(element, 1_000, 290.0));
        let mut inventory = Inventory::default();
        let mut hold = sim::DigHold::default();
        hold.target(&sim, Some(pos));
        assert_eq!(hold.progress(&sim), Some((0, ticks)));

        for elapsed in 1..ticks {
            assert_eq!(
                hold.advance(&mut sim, &mut inventory),
                None,
                "{element:?} was dug after {elapsed} of {ticks} Ticks"
            );
            assert_eq!(hold.progress(&sim), Some((elapsed, ticks)));
        }
        assert_eq!(hold.advance(&mut sim, &mut inventory), Some(true));

        assert_eq!(sim.get(pos), Cell::VACUUM);
        assert_eq!(inventory.slots[0], Some(cell(element, 1_000, 290.0)));
    }
}

#[test]
fn rejected_transfers_preserve_both_sides() {
    let mut elements = ElementTable::new();
    let granite = elements.add(Element::new("Granite").density(2.0));
    let dirt = elements.add(Element::new("Dirt"));
    let rock = elements.add(Element::new("Bedrock"));
    let mut sim = Simulation::new(elements);
    let pos = CellPos::new(0, 0, 0);
    let mut inventory = Inventory::default();
    inventory.slots.fill(Some(cell(dirt, 1, 280.0)));
    sim.set(pos, cell(granite, 100, 300.0));
    for first in [cell(dirt, 1, 280.0), cell(granite, u32::MAX, 280.0)] {
        inventory.slots[0] = Some(first);
        let before = inventory;
        assert!(!inventory.dig(&mut sim, pos));
        assert_eq!(inventory, before);
        assert_eq!(sim.get(pos), cell(granite, 100, 300.0));
    }
    sim.set(pos, cell(rock, 1, 300.0));
    inventory = Inventory::default();
    assert!(!inventory.dig(&mut sim, pos));
    inventory.slots[0] = Some(cell(granite, 3000, 300.0));
    assert!(!inventory.place(&mut sim, pos)); // Occupied face destination.
    sim.set(pos, Cell::VACUUM);
    for grams in [0, 2001, 3001, u32::MAX] {
        inventory.grams = grams;
        let before = inventory;
        assert!(!inventory.place(&mut sim, pos));
        assert_eq!(inventory, before);
        assert_eq!(sim.get(pos), Cell::VACUUM);
    }
}

struct EmptyPlanet;
impl sim::ChunkSource for EmptyPlanet {
    fn generate(&self, _: sim::ChunkPos) -> Vec<Cell> {
        vec![Cell::VACUUM; sim::CHUNK_SIZE.pow(3)]
    }
}

#[test]
fn a_full_stack_can_be_placed_underwater_across_a_seam() {
    let mut elements = ElementTable::new();
    let granite = elements.add(Element::new("Granite").density(2700.0));
    let water = elements.add(test_liquid("Water", 1000.0));
    let mut sim =
        Simulation::with_bounds(elements, Box::new(EmptyPlanet), sim::Bounds::wrapped(8, 8));
    let pos = CellPos::new(-1, 0, 0);
    let alias = CellPos::new(255, 0, 0);
    let mut inventory = Inventory::default();
    sim.set(pos, cell(granite, 2500, 301.15));
    assert!(inventory.dig(&mut sim, alias));
    sim.set(alias, cell(water, 1000, 280.0));
    inventory.grams = 2500;
    assert!(inventory.place(&mut sim, pos));
    assert_eq!(inventory.slots[0], None);
    assert_eq!(sim.get(alias), cell(granite, 2500, 301.15));
    assert_eq!(sim.total_mass_grams(), 3500);
    assert!(!inventory.place(&mut sim, pos));
    assert_eq!(sim.total_mass_grams(), 3500);
}

/// The total Mass in `inventory`'s slots. An arrangement only moves stacks, so it never changes
/// this: a stack left in two slots would count twice.
fn carried_grams(inventory: &Inventory) -> u64 {
    inventory
        .slots
        .iter()
        .flatten()
        .map(|stack| u64::from(stack.mass_grams))
        .sum()
}

/// Applies `arrangement`, expecting it to change the Inventory, and checks that it kept every
/// gram.
fn arrange(inventory: &mut Inventory, arrangement: Arrangement) {
    let before = carried_grams(inventory);
    assert!(
        inventory.arrange(arrangement),
        "{arrangement:?} was refused"
    );
    assert_eq!(carried_grams(inventory), before, "{arrangement:?}");
}

#[test]
fn dropping_a_stack_moves_merges_or_swaps() {
    let mut elements = ElementTable::new();
    let granite = elements.add(Element::new("Granite"));
    let ice = elements.add(Element::new("Ice"));
    let mut inv = Inventory::default();
    inv.slots[0] = Some(cell(granite, 150, 300.0));

    arrange(
        &mut inv,
        Arrangement::Drop {
            source: 0,
            destination: 20,
        },
    );
    assert_eq!(inv.slots[0], None);
    assert_eq!(inv.slots[20], Some(cell(granite, 150, 300.0)));

    inv.slots[3] = Some(cell(granite, 50, 340.0));
    arrange(
        &mut inv,
        Arrangement::Drop {
            source: 3,
            destination: 20,
        },
    );
    assert_eq!(inv.slots[3], None);
    let merged = inv.slots[20].unwrap();
    assert_eq!((merged.element, merged.mass_grams), (granite, 200));
    // (150 g × 300 K + 50 g × 340 K) / 200 g = 310 K; the tolerance allows for f32 rounding.
    assert!((merged.temperature_k - 310.0).abs() < 0.01);

    inv.slots[4] = Some(cell(ice, 75, 250.0));
    arrange(
        &mut inv,
        Arrangement::Drop {
            source: 4,
            destination: 20,
        },
    );
    assert_eq!(inv.slots[4], Some(merged));
    assert_eq!(inv.slots[20], Some(cell(ice, 75, 250.0)));
}

#[test]
fn a_stack_moved_out_of_the_hotbar_is_no_longer_on_a_key() {
    let mut elements = ElementTable::new();
    let dirt = elements.add(Element::new("Dirt").density(1500.0));
    let mut sim = Simulation::new(elements);
    let pos = CellPos::new(0, 0, 0);
    let mut inv = Inventory::default();
    inv.slots[0] = Some(cell(dirt, 4_500, 290.0));
    inv.selected = 0;
    inv.grams = 1_000;
    assert_eq!(inv.selected_stack(), inv.slots[0]);

    arrange(
        &mut inv,
        Arrangement::Drop {
            source: 0,
            destination: 1,
        },
    );
    assert_eq!(inv.selected_stack(), None);
    let before = inv;
    assert!(!inv.place(&mut sim, pos));
    assert_eq!(inv, before);
    assert_eq!(sim.get(pos), Cell::VACUUM);
    assert_eq!(carried_grams(&inv), 4_500);

    inv.selected = 1;
    assert!(inv.place(&mut sim, pos));
    assert_eq!(sim.get(pos), cell(dirt, 1_000, 290.0));
    assert_eq!(inv.slots[1], Some(cell(dirt, 3_500, 290.0)));
    // 1,000 g placed + 3,500 g still carried = the 4,500 g picked up.
    assert_eq!(carried_grams(&inv), 3_500);
}

#[test]
fn shift_click_moves_between_hotbar_and_storage() {
    let mut elements = ElementTable::new();
    let granite = elements.add(Element::new("Granite"));
    let ice = elements.add(Element::new("Ice"));
    let dirt = elements.add(Element::new("Dirt"));
    let mut inv = Inventory::default();
    inv.slots[2] = Some(cell(granite, 100, 300.0));
    inv.slots[5] = Some(cell(ice, 40, 250.0));

    // From the Hotbar to the first empty storage slot.
    arrange(&mut inv, Arrangement::QuickMove { slot: 2 });
    assert_eq!(inv.slots[2], None);
    assert_eq!(inv.slots[9], Some(cell(granite, 100, 300.0)));

    // From storage into the Hotbar stack of its Element.
    inv.slots[30] = Some(cell(ice, 60, 250.0));
    arrange(&mut inv, Arrangement::QuickMove { slot: 30 });
    assert_eq!(inv.slots[30], None);
    assert_eq!(inv.slots[5], Some(cell(ice, 100, 250.0)));

    // With no Hotbar stack of its Element, into the first empty Hotbar slot.
    arrange(&mut inv, Arrangement::QuickMove { slot: 9 });
    assert_eq!(inv.slots[9], None);
    assert_eq!(inv.slots[0], Some(cell(granite, 100, 300.0)));

    // A Hotbar full of other Elements takes nothing from storage.
    for slot in 0..9 {
        inv.slots[slot] = Some(cell(ice, 1, 250.0));
    }
    inv.slots[20] = Some(cell(dirt, 10, 280.0));
    let before = inv;
    assert!(!inv.arrange(Arrangement::QuickMove { slot: 20 }));
    assert_eq!(inv, before);
}

#[test]
fn a_hotbar_key_over_a_slot_swaps_it_with_that_hotbar_slot() {
    let mut elements = ElementTable::new();
    let granite = cell(elements.add(Element::new("Granite")), 150, 300.0);
    let ice = cell(elements.add(Element::new("Ice")), 75, 250.0);
    let mut inv = Inventory::default();
    inv.slots[30] = Some(granite);
    inv.slots[2] = Some(ice);

    arrange(&mut inv, Arrangement::SwapWithHotbar { slot: 30, key: 2 });
    assert_eq!((inv.slots[2], inv.slots[30]), (Some(granite), Some(ice)));

    // An empty slot swaps too: the Hotbar stack leaves for it.
    inv.slots[30] = None;
    arrange(&mut inv, Arrangement::SwapWithHotbar { slot: 30, key: 2 });
    assert_eq!((inv.slots[2], inv.slots[30]), (None, Some(granite)));
}

#[test]
fn dug_matter_fills_the_hotbar_first() {
    let mut elements = ElementTable::new();
    let granite = elements.add(Element::new("Granite").density(2700.0));
    let ice = elements.add(Element::new("Ice").density(917.0));
    let dirt = elements.add(Element::new("Dirt").density(1500.0));
    let mut sim = Simulation::new(elements);
    let pos = CellPos::new(0, 0, 0);
    let mut inv = Inventory::default();
    let mut dig = |inv: &mut Inventory, dug: Cell| {
        sim.set(pos, dug);
        assert!(inv.dig(&mut sim, pos));
    };

    dig(&mut inv, cell(granite, 100, 300.0));
    assert_eq!(inv.slots[0], Some(cell(granite, 100, 300.0)));
    dig(&mut inv, cell(ice, 50, 250.0));
    assert_eq!(inv.slots[1], Some(cell(ice, 50, 250.0)));
    dig(&mut inv, cell(granite, 100, 300.0));
    assert_eq!(inv.slots[0], Some(cell(granite, 200, 300.0)));

    for slot in 0..9 {
        inv.slots[slot] = Some(cell(if slot % 2 == 0 { granite } else { ice }, 1, 280.0));
    }
    dig(&mut inv, cell(dirt, 30, 290.0));
    assert_eq!(inv.slots[9], Some(cell(dirt, 30, 290.0)));
}

#[test]
fn invalid_arrangements_change_nothing() {
    let mut elements = ElementTable::new();
    let granite = elements.add(Element::new("Granite"));
    let mut inv = Inventory::default();
    inv.slots[0] = Some(cell(granite, u32::MAX, 300.0));
    inv.slots[1] = Some(cell(granite, 1, 300.0));
    inv.slots[35] = Some(cell(granite, 5, 300.0));
    for arrangement in [
        // From an empty slot.
        Arrangement::Drop {
            source: 4,
            destination: 0,
        },
        // Onto its own slot.
        Arrangement::Drop {
            source: 1,
            destination: 1,
        },
        // An index past the last slot.
        Arrangement::Drop {
            source: 36,
            destination: 0,
        },
        Arrangement::Drop {
            source: 35,
            destination: 36,
        },
        Arrangement::QuickMove { slot: 36 },
        Arrangement::SwapWithHotbar { slot: 36, key: 0 },
        // A key past the Hotbar.
        Arrangement::SwapWithHotbar { slot: 35, key: 9 },
        // A merge whose Mass would overflow u32: u32::MAX g + 1 g.
        Arrangement::Drop {
            source: 1,
            destination: 0,
        },
        Arrangement::Drop {
            source: 0,
            destination: 1,
        },
    ] {
        let before = inv;
        assert!(!inv.arrange(arrangement), "{arrangement:?} was applied");
        assert_eq!(inv, before, "{arrangement:?}");
    }
}
