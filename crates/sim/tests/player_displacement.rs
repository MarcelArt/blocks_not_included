mod common;

use common::*;
use sim::{Cell, CellPos, ChunkPos, ElementTable, Simulation};

const HEAD: CellPos = CellPos::new(0, 0, 0);

/// Whether `a` and `b` share a face.
fn touching(a: CellPos, b: CellPos) -> bool {
    (a.x - b.x).abs() + (a.y - b.y).abs() + (a.z - b.z).abs() == 1
}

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
fn placing_into_uniform_oxygen_merges_the_gas_into_an_equal_neighbour() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let oxygen = elements.add(test_gas("Oxygen", 1.0));
    let mut sim = Simulation::new(elements);
    let room = SealedBox::build(
        &mut sim,
        wall,
        CellPos::new(-1, -1, -1),
        CellPos::new(1, 1, 1),
    );
    let inside = room.inside();
    for &pos in &inside {
        sim.set(pos, cell(oxygen, 1000, 300.0));
    }
    let before = sim.total_mass_grams();
    let solid = cell(wall, 123, 290.0);
    // No neighbour holds less than the centre's 1,000 g, which used to refuse the placement.
    assert!(sim.place_solid(HEAD, solid));
    assert_eq!(sim.get(HEAD), solid);
    let merged: Vec<CellPos> = inside
        .iter()
        .copied()
        .filter(|&p| sim.get(p) == cell(oxygen, 2000, 300.0)) // 1,000 g + 1,000 g, both at 300 K.
        .collect();
    assert_eq!(merged.len(), 1);
    assert!(touching(merged[0], HEAD));
    assert_eq!(sim.total_mass_grams(), before + 123);
    assert_eq!(grams_by_element(&sim, &inside)[&oxygen], 27_000); // 27 Cells × 1,000 g.
}

#[test]
fn carbon_dioxide_walled_in_by_oxygen_takes_the_place_of_merged_oxygen() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let oxygen = elements.add(test_gas("Oxygen", 1.0));
    let co2 = elements.add(test_gas("Carbon Dioxide", 2.0));
    let mut sim = Simulation::new(elements);
    let room = SealedBox::build(
        &mut sim,
        wall,
        CellPos::new(-2, -2, -2),
        CellPos::new(2, 2, 2),
    );
    let inside = room.inside();
    for &pos in &inside {
        sim.set(pos, cell(oxygen, 1000, 290.0));
    }
    sim.set(HEAD, cell(co2, 50, 310.0));
    assert!(sim.place_solid(HEAD, cell(wall, 123, 290.0)));

    let bubble: Vec<CellPos> = inside
        .iter()
        .copied()
        .filter(|&p| sim.get(p) == cell(co2, 50, 310.0))
        .collect();
    assert_eq!(bubble.len(), 1);
    assert!(touching(bubble[0], HEAD));
    let merged: Vec<CellPos> = inside
        .iter()
        .copied()
        .filter(|&p| sim.get(p) == cell(oxygen, 2000, 290.0)) // 1,000 g + 1,000 g, both at 290 K.
        .collect();
    assert_eq!(merged.len(), 1);
    assert!(touching(merged[0], bubble[0]));
    let grams = grams_by_element(&sim, &inside);
    assert_eq!(grams[&oxygen], 124_000); // 124 Oxygen Cells × 1,000 g, two of them now one.
    assert_eq!(grams[&co2], 50);
}

#[test]
fn surface_water_moves_up_into_the_cell_an_oxygen_merge_frees() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let oxygen = elements.add(test_gas("Oxygen", 1.0));
    let water = elements.add(test_liquid("Water", 1000.0));
    let mut sim = Simulation::new(elements);
    let above = CellPos::new(0, 1, 0);
    let top = CellPos::new(0, 2, 0);
    let column = SealedBox::build(&mut sim, wall, HEAD, top);
    sim.set(HEAD, cell(water, 600_000, 300.0));
    sim.set(above, cell(oxygen, 1000, 280.0));
    sim.set(top, cell(oxygen, 1000, 300.0));
    assert!(sim.place_solid(HEAD, cell(wall, 123, 290.0)));
    assert_eq!(sim.get(above), cell(water, 600_000, 300.0));
    assert_eq!(sim.get(top), cell(oxygen, 2000, 290.0)); // (1,000 × 280 + 1,000 × 300) / 2,000.
    let invariants = Invariants::record(&sim, column.all()).with_capacity(water, 1_000_000);
    run_ticks(&mut sim, 2, &invariants);
}

#[test]
fn a_gas_bubble_takes_the_place_of_water_that_overflows_its_neighbour() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let co2 = elements.add(test_gas("Carbon Dioxide", 2.0));
    let water = elements.add(test_liquid("Water", 1000.0));
    let mut sim = Simulation::new(elements);
    let near = CellPos::new(1, 0, 0);
    let far = CellPos::new(2, 0, 0);
    // Vacuum beyond the far Water Cell, so liquid flow has somewhere to shed its overflow.
    let corridor = SealedBox::build(&mut sim, wall, HEAD, CellPos::new(3, 0, 0));
    sim.set(HEAD, cell(co2, 30, 310.0));
    sim.set(near, cell(water, 1_000_000, 280.0));
    sim.set(far, cell(water, 1_000_000, 300.0));
    assert!(sim.place_solid(HEAD, cell(wall, 123, 290.0)));
    assert_eq!(sim.get(near), cell(co2, 30, 310.0));
    // (1,000,000 × 280 + 1,000,000 × 300) / 2,000,000, twice a full Cell until flow sheds it.
    assert_eq!(sim.get(far), cell(water, 2_000_000, 290.0));
    let invariants = Invariants::record(&sim, corridor.all()).with_capacity(water, 1_000_000);
    run_ticks(&mut sim, 2, &invariants);
}

#[test]
fn a_route_of_eight_cells_clears_and_nine_is_overpressurized() {
    assert_eq!(sim::CLEARING_REACH, 8);
    for vacuum_at in [8, 9] {
        let mut elements = ElementTable::new();
        let wall = elements.add(test_wall());
        let oxygen = elements.add(test_gas("Oxygen", 1.0));
        let co2 = elements.add(test_gas("Carbon Dioxide", 2.0));
        let mut sim = Simulation::new(elements);
        let corridor: Vec<CellPos> = (0..=vacuum_at).map(|x| CellPos::new(x, 0, 0)).collect();
        let vacuum = corridor[vacuum_at as usize];
        SealedBox::build(&mut sim, wall, HEAD, vacuum);
        // Oxygen at the target, then Carbon Dioxide and Oxygen in turn, so no two neighbours share
        // an Element. Each Cell has its own temperature, so it can be followed along the route.
        for (i, &pos) in corridor.iter().enumerate().filter(|&(_, &p)| p != vacuum) {
            let gas = if i % 2 == 0 { oxygen } else { co2 };
            sim.set(pos, cell(gas, 1000, 300.0 + i as f32));
        }
        let before: Vec<Cell> = corridor.iter().map(|&pos| sim.get(pos)).collect();
        let checkpoint = sim.checkpoint();
        let placed = sim.place_solid(HEAD, cell(wall, 123, 290.0));
        if vacuum_at == 8 {
            assert!(placed);
            // P1 … P7 each take what the Cell nearer the target held. P8 takes the Carbon Dioxide
            // from P7 whole: 1,000 g merging into Vacuum keeps its 307 K.
            for (i, (&pos, &was)) in corridor[1..].iter().zip(&before).enumerate() {
                assert_eq!(sim.get(pos), was, "P{}", i + 1);
            }
            assert_eq!(sim.get(vacuum), cell(co2, 1000, 307.0));
        } else {
            assert!(!placed);
            assert_eq!(sim.checkpoint(), checkpoint);
        }
    }
}

#[test]
fn placing_a_solid_fills_water_neighbours_least_full_first_then_overflows() {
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
            sim.set(left, cell(water, 600000, 280.0));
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
            // The least full neighbour fills first: (500 × 280 + 500 × 320) / 1,000.
            assert_eq!(sim.get(right), cell(water, 1000000, 300.0));
            // The 600 kg neighbour takes the last 100 kg: (600 × 280 + 100 × 320) / 700.
            assert_eq!(sim.get(left).mass_grams, 700000);
            assert!((sim.get(left).temperature_k - 285.714).abs() < 0.001);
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
fn a_clearing_route_crosses_a_seam() {
    let bounds = sim::Bounds::wrapped(8, 8);
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let oxygen = elements.add(test_gas("Oxygen", 1.0));
    let co2 = elements.add(test_gas("Carbon Dioxide", 2.0));
    let mut sim = Simulation::with_bounds(elements, Box::new(VacuumSource), bounds);
    SealedBox::build(&mut sim, wall, HEAD, HEAD);
    // The only opening is a pocket of Carbon Dioxide across the Seam, with Vacuum beyond it.
    sim.set(CellPos::new(-1, 0, 0), cell(co2, 50, 310.0));
    sim.set(HEAD, cell(oxygen, 1000, 290.0));
    sim.take_changed_chunks();
    let solid = cell(wall, 12, 300.0);
    assert!(sim.place_solid(CellPos::new(256, 0, 0), solid));
    assert_eq!(sim.get(HEAD), solid);
    assert_eq!(sim.get(CellPos::new(255, 0, 0)), cell(oxygen, 1000, 290.0));
    // x = 254, the Vacuum at x = −2: 50 g merging into Vacuum keeps its 310 K.
    assert_eq!(sim.get(CellPos::new(254, 0, 0)), cell(co2, 50, 310.0));
    let changed = sim.take_changed_chunks();
    assert!(changed.contains(&ChunkPos::new(0, 0, 0)), "{changed:?}");
    assert!(changed.contains(&ChunkPos::new(7, 0, 0)), "{changed:?}");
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
    // Sealed around both, so the fluid in `inside` has nowhere to go either.
    SealedBox::build(&mut sim, wall, inside, target);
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
