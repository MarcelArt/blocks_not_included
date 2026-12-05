mod common;
use common::*;
use sim::{Cell, CellPos, Element, ElementTable, Inventory, Simulation};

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
    let ice = elements.add(Element::new("Ice"));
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

#[test]
fn swapping_stacks_keeps_all_shortcuts_with_their_material() {
    let mut elements = ElementTable::new();
    let a = cell(elements.add(Element::new("Granite")), 150, 300.0);
    let b = cell(elements.add(Element::new("Ice")), 75, 250.0);
    let mut inv = Inventory::default();
    inv.slots[0] = Some(a);
    inv.slots[35] = Some(b);
    inv.hotbar[2] = 35;
    inv.hotbar[8] = 0;
    inv.swap_slots(0, 35);
    assert_eq!((inv.slots[0], inv.slots[35]), (Some(b), Some(a)));
    assert_eq!(inv.hotbar, [35, 1, 0, 3, 4, 5, 6, 7, 35]);
}
