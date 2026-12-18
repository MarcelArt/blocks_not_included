//! Loose solids falling (step 58): each run of Loose Cells stacked on gas, Vacuum or a lighter
//! liquid moves down one Cell per Tick, and the fluid below rises into the Cell the run left.

mod common;

use common::*;
use sim::{Cell, CellPos, Edit, Element, ElementId, ElementTable, SimSettings, Simulation};

/// A full Cell of a Density-1600 solid: 1600 kg/m³ × 1 m³ = 1,600,000 g.
const SAND: u32 = 1_600_000;

/// A Loose solid as dense as the shipped Sand. It conducts no heat, so its temperature changes
/// only if it mixes with something, which a Loose Cell never does.
fn test_sand() -> Element {
    Element::new("TestSand")
        .density(1_600.0)
        .specific_heat(0.8)
        .loose(true)
}

/// The Cells of a shaft one Cell wide at x = `x`, z = 0, from y = `bottom` to `top` inclusive.
fn shaft(x: i32, bottom: i32, top: i32) -> Vec<CellPos> {
    (bottom..=top).map(|y| CellPos::new(x, y, 0)).collect()
}

/// A simulation with conduction off, so temperatures change only where Mass moves.
fn without_conduction(elements: ElementTable) -> Simulation {
    let mut sim = Simulation::new(elements);
    sim.set_settings(SimSettings {
        conduction_multiplier: 0.0,
        ..SimSettings::default()
    })
    .expect("valid settings");
    sim
}

/// The Element at each Cell of `cells`, bottom first.
fn elements_at(sim: &Simulation, cells: &[CellPos]) -> Vec<ElementId> {
    cells.iter().map(|&pos| sim.get(pos).element).collect()
}

#[test]
fn a_loose_cell_falls_one_cell_per_tick_and_lands() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let sand = elements.add(test_sand());
    let mut sim = Simulation::new(elements);
    let shaft = shaft(0, 0, 5);
    let sealed = SealedBox::build(&mut sim, wall, shaft[0], shaft[5]);
    let grain = cell(sand, SAND, 300.0);
    sim.set(shaft[5], grain);
    let invariants = Invariants::record(&sim, sealed.all());

    run_ticks(&mut sim, 1, &invariants);
    assert_eq!(sim.get(shaft[4]), grain);
    assert_eq!(sim.get(shaft[5]), Cell::VACUUM);

    // One Cell per Tick: 4 more Ticks take it from y = 4 to y = 0.
    run_ticks(&mut sim, 4, &invariants);
    assert_eq!(sim.get(shaft[0]), grain);
    for &pos in &shaft[1..] {
        assert_eq!(sim.get(pos), Cell::VACUUM, "{pos:?}");
    }

    // It lands on the wall and stays.
    assert_at_rest(&mut sim, 20, &sealed.all(), &invariants);
}

#[test]
fn a_stack_of_loose_cells_falls_together() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let sand = elements.add(test_sand());
    let mut sim = without_conduction(elements);
    let shaft = shaft(0, 0, 5);
    let sealed = SealedBox::build(&mut sim, wall, shaft[0], shaft[5]);
    // Each Cell of the stack at its own temperature, so its order shows.
    let stack = [301.0, 302.0, 303.0].map(|kelvin| cell(sand, SAND, kelvin));
    for (y, grain) in (3..).zip(stack) {
        sim.set(shaft[y], grain);
    }
    let invariants = Invariants::record(&sim, sealed.all());

    run_ticks(&mut sim, 1, &invariants);
    // The whole run moves down one Cell, in order, and Vacuum takes the top Cell's place.
    assert_eq!(sim.get(shaft[2]), stack[0]);
    assert_eq!(sim.get(shaft[3]), stack[1]);
    assert_eq!(sim.get(shaft[4]), stack[2]);
    assert_eq!(sim.get(shaft[5]), Cell::VACUUM);

    // Two more Ticks bring the bottom of the run from y = 2 to y = 0.
    run_ticks(&mut sim, 2, &invariants);
    assert_eq!(sim.get(shaft[0]), stack[0]);
    assert_eq!(sim.get(shaft[1]), stack[1]);
    assert_eq!(sim.get(shaft[2]), stack[2]);
    for &pos in &shaft[3..] {
        assert_eq!(sim.get(pos), Cell::VACUUM, "{pos:?}");
    }
}

#[test]
fn the_gas_below_rises_into_the_cell_the_run_left() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let sand = elements.add(test_sand());
    let gas = elements.add(test_gas("TestGas", 1.43));
    let mut sim = without_conduction(elements);
    let shaft = shaft(0, 0, 1);
    let sealed = SealedBox::build(&mut sim, wall, shaft[0], shaft[1]);
    sim.set(shaft[1], cell(sand, SAND, 300.0));
    sim.set(shaft[0], cell(gas, 1_430, 350.0));
    let invariants = Invariants::record(&sim, sealed.all());

    run_ticks(&mut sim, 1, &invariants);

    // The Cells swap entirely: Element, Mass and temperature.
    assert_eq!(sim.get(shaft[0]), cell(sand, SAND, 300.0));
    assert_eq!(sim.get(shaft[1]), cell(gas, 1_430, 350.0));
}

#[test]
fn loose_cells_sink_through_lighter_liquid_and_rest_on_denser_liquid() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let sand = elements.add(test_sand());
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let magma = elements.add(test_liquid("TestMagma", 2_600.0));
    let mut sim = Simulation::new(elements);
    // Full liquid Cells: Density × 1 m³.
    let (full_water, full_magma) = (1_000_000, 2_600_000);
    let over_water = shaft(0, 0, 1);
    let over_magma = shaft(3, 0, 1);
    let mut cells = SealedBox::build(&mut sim, wall, over_water[0], over_water[1]).all();
    cells.extend(SealedBox::build(&mut sim, wall, over_magma[0], over_magma[1]).all());
    let grain = cell(sand, SAND, 300.0);
    sim.set(over_water[1], grain);
    sim.set(over_water[0], cell(water, full_water, 300.0));
    sim.set(over_magma[1], grain);
    sim.set(over_magma[0], cell(magma, full_magma, 300.0));
    let invariants = Invariants::record(&sim, cells.clone())
        .with_capacity(water, full_water)
        .with_capacity(magma, full_magma);

    run_ticks(&mut sim, 1, &invariants);

    // Sand (1600 kg/m³) sinks through Water (1000 kg/m³), which rises with all its Mass.
    assert_eq!(sim.get(over_water[0]), grain);
    assert_eq!(sim.get(over_water[1]), cell(water, full_water, 300.0));
    // Magma (2600 kg/m³) is denser, so the Sand rests on it.
    assert_eq!(sim.get(over_magma[1]), grain);
    assert_eq!(sim.get(over_magma[0]), cell(magma, full_magma, 300.0));
    assert_at_rest(&mut sim, 20, &cells, &invariants);
}

#[test]
fn a_loose_cell_never_slides_sideways() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let sand = elements.add(test_sand());
    let mut sim = Simulation::new(elements);
    // A 3 × 2 × 3 room with a one-Cell pillar in its middle and the Sand on top of it, so every
    // sideways neighbour of the Sand is Vacuum, and so is every Cell below those.
    let sealed = SealedBox::build(
        &mut sim,
        wall,
        CellPos::new(-1, 0, -1),
        CellPos::new(1, 1, 1),
    );
    let (pillar, top) = (CellPos::new(0, 0, 0), CellPos::new(0, 1, 0));
    sim.set(pillar, cell(wall, 1_000, 300.0));
    sim.set(top, cell(sand, SAND, 300.0));
    let invariants = Invariants::record(&sim, sealed.all());

    assert_at_rest(&mut sim, 50, &sealed.all(), &invariants);

    assert_eq!(sim.get(top), cell(sand, SAND, 300.0));
}

#[test]
fn digging_the_support_makes_a_loose_cell_fall_on_the_next_tick() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let sand = elements.add(test_sand());
    let mut sim = Simulation::new(elements);
    let shaft = shaft(0, -1, 1);
    let sealed = SealedBox::build(&mut sim, wall, shaft[0], shaft[2]);
    let grain = cell(sand, SAND, 300.0);
    sim.set(shaft[1], cell(wall, 1_000, 300.0));
    sim.set(shaft[2], grain);
    let invariants = Invariants::record(&sim, sealed.all());
    run_ticks(&mut sim, 5, &invariants);
    assert_at_rest(&mut sim, 5, &sealed.all(), &invariants);

    assert!(sim.apply(Edit::Dig { pos: shaft[1] }));
    // Digging takes the wall's Mass out of the world, so the invariants start again from here.
    let invariants = Invariants::record(&sim, sealed.all());

    run_ticks(&mut sim, 1, &invariants);
    assert_eq!(sim.get(shaft[1]), grain);
    assert_eq!(sim.get(shaft[2]), Cell::VACUUM);

    run_ticks(&mut sim, 1, &invariants);
    assert_eq!(sim.get(shaft[0]), grain);
    assert_eq!(sim.get(shaft[1]), Cell::VACUUM);
}

#[test]
fn a_settled_chunk_wakes_when_the_cell_under_its_loose_cell_is_dug() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let sand = elements.add(test_sand());
    let mut sim = Simulation::new(elements);
    // The default Active Region around the origin spans Chunk layers −1 and 0, which meet
    // between y = −1 and y = 0. The Sand sits on the bottom row of layer 0, on a wall in the top
    // row of layer −1, with Vacuum below that.
    let (vacuum, support, top) = (
        CellPos::new(0, -2, 0),
        CellPos::new(0, -1, 0),
        CellPos::new(0, 0, 0),
    );
    let grain = cell(sand, SAND, 300.0);
    sim.set(support, cell(wall, 1_000, 300.0));
    sim.set(top, grain);
    let invariants = Invariants::record(&sim, vec![vacuum, support, top]);
    for _ in 0..10 {
        if sim.stats().settled_chunks == 2 {
            break;
        }
        run_ticks(&mut sim, 1, &invariants);
    }
    assert_eq!(sim.stats().settled_chunks, 2, "{:?}", sim.stats());

    assert!(sim.apply(Edit::Dig { pos: support }));
    let invariants = Invariants::record(&sim, vec![vacuum, support, top]);
    run_ticks(&mut sim, 1, &invariants);

    // The dug Chunk wakes, and its Settled neighbour above takes part along their shared face.
    assert_eq!(sim.get(support), grain);
    assert_eq!(sim.get(top), Cell::VACUUM);
}

#[test]
fn a_loose_cell_falls_into_a_chunk_of_nothing_but_vacuum() {
    let mut elements = ElementTable::new();
    let sand = elements.add(test_sand());
    let mut sim = Simulation::new(elements);
    // The Sand sits on the bottom row of Chunk layer 0. Nothing was ever set in layer −1 below
    // it, so that Chunk holds nothing but Vacuum, and the Sand's fall is the first thing to
    // enter it.
    let (below, top) = (CellPos::new(0, -1, 0), CellPos::new(0, 0, 0));
    let grain = cell(sand, SAND, 300.0);
    sim.set(top, grain);
    let invariants = Invariants::record(&sim, vec![below, top]);

    run_ticks(&mut sim, 1, &invariants);

    assert_eq!(sim.get(below), grain);
    assert_eq!(sim.get(top), Cell::VACUUM);
}

#[test]
fn a_solid_that_is_not_loose_never_falls() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let mut sim = Simulation::new(elements);
    let shaft = shaft(0, 0, 2);
    let sealed = SealedBox::build(&mut sim, wall, shaft[0], shaft[2]);
    sim.set(shaft[2], cell(wall, 1_000, 300.0));
    let invariants = Invariants::record(&sim, sealed.all());

    assert_at_rest(&mut sim, 20, &sealed.all(), &invariants);

    assert_eq!(sim.get(shaft[2]), cell(wall, 1_000, 300.0));
}

#[test]
fn falling_is_mirror_symmetric() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let sand = elements.add(test_sand());
    let mut sim = Simulation::new(elements);
    // A room 3 Cells wide and 4 tall, with a Sand Cell high up at each side.
    let sealed = SealedBox::build(
        &mut sim,
        wall,
        CellPos::new(-1, 0, 0),
        CellPos::new(1, 3, 0),
    );
    let grain = cell(sand, SAND, 300.0);
    sim.set(CellPos::new(-1, 3, 0), grain);
    sim.set(CellPos::new(1, 3, 0), grain);
    let invariants = Invariants::record(&sim, sealed.all());

    run_ticks(&mut sim, 3, &invariants);

    for pos in sealed.all() {
        let mirror = CellPos::new(-pos.x, pos.y, pos.z);
        assert_eq!(sim.get(pos), sim.get(mirror), "{pos:?} and {mirror:?}");
    }
    // Both fell 3 Cells, to the floor.
    assert_eq!(
        elements_at(&sim, &shaft(-1, 0, 3)),
        [
            sand,
            ElementId::VACUUM,
            ElementId::VACUUM,
            ElementId::VACUUM
        ]
    );
}
