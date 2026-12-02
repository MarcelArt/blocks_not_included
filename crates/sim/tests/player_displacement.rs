mod common;

use common::*;
use sim::{CellPos, ElementTable, Simulation};

const HEAD: CellPos = CellPos::new(0, 0, 0);

#[test]
fn exhaling_in_uniform_oxygen_moves_one_whole_cell_and_then_merges_breaths() {
    let mut elements = ElementTable::new();
    let oxygen = elements.add(test_gas("Oxygen", 1.0));
    let co2 = elements.add(test_gas("Carbon Dioxide", 2.0));
    let mut sim = Simulation::new(elements);
    let room = cuboid(CellPos::new(-1, -1, -1), CellPos::new(1, 1, 1));
    for &pos in &room {
        sim.set(pos, cell(oxygen, 1000, 280.0));
    }
    sim.set(HEAD, cell(oxygen, 1000, 320.0));
    assert!(sim.exhale(HEAD, 2, 310.0));
    assert_eq!(sim.get(HEAD), cell(co2, 2, 310.0));
    assert_eq!(
        room.iter()
            .filter(|&&p| sim.get(p) == cell(oxygen, 2000, 300.0))
            .count(),
        1
    );
    assert!(sim.exhale(HEAD, 2, 300.0));
    assert_eq!(sim.get(HEAD), cell(co2, 4, 305.0));
    assert_eq!(sim.total_mass_grams(), 27004); // 27 oxygen Cells plus two breaths.
}

#[test]
fn placing_a_solid_uses_lower_mass_water_before_overflowing() {
    for openings in [1, 2] {
        let mut elements = ElementTable::new();
        let wall = elements.add(test_wall());
        let water = elements.add(test_liquid("Water", 1000.0));
        let mut sim = Simulation::new(elements);
        let room = SealedBox::build(
            &mut sim,
            wall,
            CellPos::new(-1, 0, 0),
            CellPos::new(2, 0, 0),
        );
        let left = CellPos::new(-1, 0, 0);
        let right = CellPos::new(1, 0, 0);
        sim.set(HEAD, cell(water, 600000, 320.0));
        if openings == 2 {
            sim.set(left, cell(water, 350000, 280.0));
            sim.set(right, cell(water, 350000, 280.0));
        } else {
            sim.set(left, cell(water, 600000, 280.0)); // Equal Mass is ineligible.
            sim.set(right, cell(water, 500000, 280.0));
        }
        let before = sim.total_mass_grams();
        let solid = cell(wall, 123, 290.0);
        assert!(sim.place_solid(HEAD, solid));
        assert_eq!(sim.get(HEAD), solid);
        assert_eq!(sim.total_mass_grams(), before + 123);
        if openings == 2 {
            let mut masses = [sim.get(left).mass_grams, sim.get(right).mass_grams];
            masses.sort();
            assert_eq!(masses, [350000, 950000]); // One opening has room for all 600 kg.
        } else {
            assert_eq!(sim.get(right).mass_grams, 1100000);
            assert!((sim.get(right).temperature_k - 301.81818).abs() < 0.001); // (500×280 + 600×320)/1100.
        }
        let invariants = Invariants::record(&sim, room.all()).with_capacity(water, 1000000);
        run_ticks(&mut sim, 2, &invariants);
    }
}

struct VacuumSource;
impl sim::ChunkSource for VacuumSource {
    fn generate(&self, _: sim::ChunkPos) -> Vec<sim::Cell> {
        vec![sim::Cell::VACUUM; sim::CHUNK_SIZE.pow(3)]
    }
}

#[test]
fn placement_crosses_both_seams_and_marks_both_chunks_changed() {
    let bounds = sim::Bounds::wrapped(8, 8);
    for exit in [CellPos::new(-1, 0, 0), CellPos::new(0, 0, -1)] {
        let mut elements = ElementTable::new();
        let wall = elements.add(test_wall());
        let water = elements.add(test_liquid("Water", 1000.0));
        let mut sim = Simulation::with_bounds(elements, Box::new(VacuumSource), bounds);
        SealedBox::build(&mut sim, wall, HEAD, HEAD);
        sim.set(exit, cell(water, 500000, 320.0));
        sim.set(HEAD, cell(water, 600000, 320.0));
        sim.take_changed_chunks();
        assert!(sim.place_solid(CellPos::new(256, 0, 256), cell(wall, 12, 300.0)));
        assert_eq!(
            sim.get(bounds.canonical_cell(exit)),
            cell(water, 1100000, 320.0)
        );
        assert_eq!(sim.take_changed_chunks().len(), 2);
    }
}

#[test]
fn a_blocked_or_unrepresentable_transfer_changes_no_cells() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let oxygen = elements.add(test_gas("Oxygen", 1.0));
    elements.add(test_gas("Carbon Dioxide", 2.0));
    let water = elements.add(test_liquid("Water", 1000.0));
    let mut sim = Simulation::new(elements);
    let target = CellPos::new(63, 0, 0);
    let dormant = CellPos::new(64, 0, 0);
    let inside = CellPos::new(62, 0, 0);
    SealedBox::build(&mut sim, wall, target, target);
    sim.set(dormant, sim::Cell::VACUUM);
    for fluid in [oxygen, water] {
        sim.set(target, cell(fluid, u32::MAX, 280.0));
        for neighbour in [cell(wall, 1, 300.0), cell(fluid, 1, 310.0)] {
            sim.set(inside, neighbour);
            sim.take_changed_chunks();
            let before = sim.checkpoint();
            assert!(!sim.exhale(target, 2, 300.0));
            assert!(!sim.place_solid(target, cell(wall, 123, 290.0)));
            assert!(!sim.place_solid(dormant, cell(wall, 123, 290.0)));
            assert_eq!(sim.checkpoint(), before);
            assert!(sim.take_changed_chunks().is_empty());
        }
    }
}

#[test]
fn two_openings_with_350_kg_of_room_share_600_kg_before_overflow() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    // At this Density a full Cell holds 700 kg. Each opening has 350 kg free.
    let liquid = elements.add(test_liquid("TestLiquid", 700.0));
    let mut sim = Simulation::new(elements);
    let left = CellPos::new(-1, 0, 0);
    let right = CellPos::new(1, 0, 0);
    SealedBox::build(&mut sim, wall, left, right);
    for pos in [left, right] {
        sim.set(pos, cell(liquid, 350000, 280.0));
    }
    sim.set(HEAD, cell(liquid, 600000, 320.0));
    assert!(sim.place_solid(HEAD, cell(wall, 12, 300.0)));
    let mut receivers = [sim.get(left), sim.get(right)];
    receivers.sort_by_key(|c| c.mass_grams);
    assert_eq!(receivers[1], cell(liquid, 700000, 300.0)); // 350 kg + 350 kg.
    assert_eq!(receivers[0].mass_grams, 600000); // 350 kg + the remaining 250 kg.
    assert!((receivers[0].temperature_k - 296.66667).abs() < 0.001);
}
