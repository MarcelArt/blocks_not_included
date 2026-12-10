mod common;

use common::*;
use sim::{Cell, CellPos, Element, ElementId, ElementTable, Simulation, is_falling};

/// A full Cell of a Density-1000 liquid holds 1000 kg/m³ × 1 m³ = 1,000,000 g.
const FULL: u32 = 1_000_000;

/// The spreading threshold for a Density-1000 liquid: 1% of 1,000,000 g.
const SPREADING_THRESHOLD: u32 = 10_000;

/// A sealed column one Cell wide, `height` Cells tall, standing on y = 0.
fn column(height: i32) -> Vec<CellPos> {
    (0..height).map(|y| CellPos::new(0, y, 0)).collect()
}

#[test]
fn a_liquid_in_a_sealed_column_of_vacuum_ends_up_at_the_bottom() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let mut sim = Simulation::new(elements);
    let column = column(8);
    let sealed = SealedBox::build(&mut sim, wall, column[0], column[7]);
    sim.set(column[7], cell(water, 500_000, 300.0));
    let invariants = Invariants::record(&sim, sealed.all()).with_capacity(water, FULL);

    // It falls at most one Cell per Tick, so 7 Ticks reach the bottom; the rest show it stays.
    run_ticks(&mut sim, 20, &invariants);

    assert_eq!(sim.get(column[0]), cell(water, 500_000, 300.0));
    for &pos in &column[1..] {
        assert_eq!(
            sim.get(pos).element,
            ElementId::VACUUM,
            "{pos:?} still holds liquid"
        );
    }
}

#[test]
fn a_liquid_cell_above_a_gas_cell_swaps_below_it_in_one_tick() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let gas = elements.add(test_gas("TestGas", 1.0));
    let mut sim = Simulation::new(elements);
    let [below, above] = [CellPos::new(0, 0, 0), CellPos::new(0, 1, 0)];
    let sealed = SealedBox::build(&mut sim, wall, below, above);
    sim.set(above, cell(water, 400_000, 280.0));
    sim.set(below, cell(gas, 5_000, 350.0));
    let invariants = Invariants::record(&sim, sealed.all()).with_capacity(water, FULL);

    run_ticks(&mut sim, 1, &invariants);

    // The Cells swap entirely: Element, Mass and temperature.
    assert_eq!(sim.get(below), cell(water, 400_000, 280.0));
    assert_eq!(sim.get(above), cell(gas, 5_000, 350.0));
}

#[test]
fn three_full_cells_of_water_released_at_the_top_of_a_column_fill_exactly_the_bottom_three() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let mut sim = Simulation::new(elements);
    let column = column(10);
    let sealed = SealedBox::build(&mut sim, wall, column[0], column[9]);
    for &pos in &column[7..] {
        sim.set(pos, cell(water, FULL, 300.0));
    }
    let invariants = Invariants::record(&sim, sealed.all()).with_capacity(water, FULL);

    run_ticks(&mut sim, 30, &invariants);

    // Liquids do not compress: 3 × 1,000,000 g fills exactly three Cells.
    for &pos in &column[..3] {
        assert_eq!(sim.get(pos), cell(water, FULL, 300.0));
    }
    for &pos in &column[3..] {
        assert_eq!(
            sim.get(pos).element,
            ElementId::VACUUM,
            "{pos:?} still holds liquid"
        );
    }
    assert_at_rest(&mut sim, 20, &sealed.all(), &invariants);
}

#[test]
fn a_denser_liquid_above_a_lighter_one_ends_up_below_it() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let heavy = elements.add(test_liquid("Heavy", 2_000.0));
    let light = elements.add(test_liquid("Light", 1_000.0));
    let mut sim = Simulation::new(elements);
    let [below, above] = [CellPos::new(0, 0, 0), CellPos::new(0, 1, 0)];
    let sealed = SealedBox::build(&mut sim, wall, below, above);
    // A partly full heavy Cell above a full light one: Density decides, not Mass.
    sim.set(above, cell(heavy, 300_000, 320.0));
    sim.set(below, cell(light, FULL, 290.0));
    let invariants = Invariants::record(&sim, sealed.all())
        .with_capacity(heavy, 2 * FULL)
        .with_capacity(light, FULL);

    run_ticks(&mut sim, 1, &invariants);

    // The Cells swap entirely: Element, Mass and temperature.
    assert_eq!(sim.get(below), cell(heavy, 300_000, 320.0));
    assert_eq!(sim.get(above), cell(light, FULL, 290.0));
    assert_at_rest(&mut sim, 20, &sealed.all(), &invariants);
}

#[test]
fn liquid_in_a_flat_bottomed_sealed_box_settles_into_a_level_layer() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let mut sim = Simulation::new(elements);
    let sealed = SealedBox::build(&mut sim, wall, CellPos::new(0, 0, 0), CellPos::new(4, 3, 4));
    // Two full Cells stacked in a top corner: 2,000,000 g over a 5 × 5 floor is 80,000 g a Cell.
    sim.set(CellPos::new(0, 3, 0), cell(water, FULL, 300.0));
    sim.set(CellPos::new(0, 2, 0), cell(water, FULL, 300.0));
    let invariants = Invariants::record(&sim, sealed.all()).with_capacity(water, FULL);

    // The last gram-sized flows stop after about 200 Ticks; this leaves a wide margin.
    run_ticks(&mut sim, 400, &invariants);

    let (floor, above): (Vec<CellPos>, Vec<CellPos>) =
        sealed.inside().into_iter().partition(|pos| pos.y == 0);
    let grams: Vec<u32> = floor.iter().map(|&pos| sim.get(pos).mass_grams).collect();
    let (least, most) = (grams.iter().min().unwrap(), grams.iter().max().unwrap());
    assert!(
        most - least <= SPREADING_THRESHOLD,
        "the floor Cells hold from {least} g to {most} g"
    );
    for pos in above {
        assert_eq!(
            sim.get(pos).element,
            ElementId::VACUUM,
            "{pos:?} still holds liquid"
        );
    }
    assert_at_rest(&mut sim, 100, &sealed.all(), &invariants);
}

#[test]
fn liquid_spreads_into_gas_through_displacement_and_boxed_in_gas_blocks_it() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let gas = elements.add(test_gas("TestGas", 1.0));
    let other = elements.add(test_gas("OtherGas", 1.0));
    let mut sim = Simulation::new(elements);
    // Two separate rows on the floor of their own sealed boxes.
    let open = [0, 1, 2].map(|x| CellPos::new(x, 0, 0));
    let boxed = [0, 1, 2].map(|x| CellPos::new(x, 0, 10));
    let open_box = SealedBox::build(&mut sim, wall, open[0], open[2]);
    let boxed_box = SealedBox::build(&mut sim, wall, boxed[0], boxed[2]);
    // In the open row the gas next to the water can merge into its own neighbour.
    sim.set(open[0], cell(water, FULL, 300.0));
    sim.set(open[1], cell(gas, 1_000, 300.0));
    sim.set(open[2], cell(gas, 1_000, 300.0));
    // In the boxed row it touches only walls, the water and a different gas.
    sim.set(boxed[0], cell(water, FULL, 300.0));
    sim.set(boxed[1], cell(gas, 1_000, 300.0));
    sim.set(boxed[2], cell(other, 500, 300.0));
    let invariants = Invariants::record(&sim, [open_box.all(), boxed_box.all()].concat())
        .with_capacity(water, FULL);
    let boxed_before: Vec<_> = boxed_box.all().iter().map(|&pos| sim.get(pos)).collect();

    run_ticks(&mut sim, 1, &invariants);

    // The water advanced into the vacated Cell, and all of the gas merged into its neighbour:
    // 1000 g + 1000 g.
    assert_eq!(sim.get(open[1]).element, water);
    assert_eq!(sim.get(open[2]), cell(gas, 2_000, 300.0));
    let boxed_now: Vec<_> = boxed_box.all().iter().map(|&pos| sim.get(pos)).collect();
    assert_eq!(boxed_now, boxed_before, "boxed-in gas was displaced");
    assert_at_rest(&mut sim, 50, &boxed_box.all(), &invariants);
}

#[test]
fn a_column_dropped_at_the_centre_of_a_symmetric_box_spreads_equally_in_all_four_directions() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let mut sim = Simulation::new(elements);
    // Centred on x = z = 0, so the floor straddles four Chunks.
    let sealed = SealedBox::build(
        &mut sim,
        wall,
        CellPos::new(-3, 0, -3),
        CellPos::new(3, 4, 3),
    );
    // Four full Cells hanging one Cell above the floor.
    for y in 1..=4 {
        sim.set(CellPos::new(0, y, 0), cell(water, FULL, 300.0));
    }
    let invariants = Invariants::record(&sim, sealed.all()).with_capacity(water, FULL);

    for tick in 0..300 {
        run_ticks(&mut sim, 1, &invariants);
        for pos in sealed.inside() {
            // Mirroring x or z, or swapping them, maps this Cell onto its image here.
            let (a, b) = (pos.x.abs(), pos.z.abs());
            let image = CellPos::new(a.min(b), pos.y, a.max(b));
            assert_eq!(
                sim.get(pos),
                sim.get(image),
                "tick {tick}: {pos:?} differs from {image:?}"
            );
        }
    }
    // It reached every wall: 4,000,000 g over a 7 × 7 floor is about 81,600 g a Cell.
    for pos in sealed.inside().into_iter().filter(|pos| pos.y == 0) {
        assert_eq!(sim.get(pos).element, water, "{pos:?} stayed dry");
    }
}

/// A sealed box straddling eight Chunks, scattered with two liquids and two gases of varied Mass
/// and temperature and pockets of Vacuum, so every liquid and gas rule fires and competes for
/// Cells.
fn mixing_box() -> MixingBox {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let heavy_liquid = elements.add(test_liquid("HeavyLiquid", 2_000.0));
    let light_liquid = elements.add(test_liquid("LightLiquid", 1_000.0));
    let heavy_gas = elements.add(test_gas("HeavyGas", 2.0));
    let light_gas = elements.add(test_gas("LightGas", 0.09));
    let mut sim = Simulation::new(elements);
    let sealed = SealedBox::build(
        &mut sim,
        wall,
        CellPos::new(-3, -3, -3),
        CellPos::new(2, 2, 2),
    );
    for pos in sealed.inside() {
        let pattern = (pos.x * 7 + pos.y * 13 + pos.z * 5).rem_euclid(6);
        let variety = (pos.x * 31 + pos.y * 17 + pos.z * 11).rem_euclid(50) as u32;
        let kelvin = 250.0 + (pos.x * 3 + pos.y * 5 + pos.z * 7).rem_euclid(150) as f32;
        let filling = match pattern {
            0 => cell(heavy_liquid, 1_000 + variety * 40_000, kelvin),
            1 => cell(light_liquid, 1_000 + variety * 20_000, kelvin),
            2 => cell(heavy_gas, 100 + variety * 1_000, kelvin),
            3 => cell(light_gas, 100 + variety * 1_000, kelvin),
            _ => continue, // Patterns 4 and 5 stay Vacuum.
        };
        sim.set(pos, filling);
    }
    MixingBox {
        sim,
        sealed,
        liquids: [(heavy_liquid, 2 * FULL), (light_liquid, FULL)],
        gases: [heavy_gas, light_gas],
    }
}

struct MixingBox {
    sim: Simulation,
    sealed: SealedBox,
    /// Each liquid, with its capacity.
    liquids: [(ElementId, u32); 2],
    gases: [ElementId; 2],
}

#[test]
fn mixing_liquids_and_gases_conserve_mass_per_element_and_play_out_the_same_every_time() {
    let MixingBox {
        sim: mut first,
        sealed,
        liquids,
        gases,
    } = mixing_box();
    let mut second = mixing_box().sim;
    let invariants = liquids.into_iter().fold(
        Invariants::record(&first, sealed.all()),
        |invariants, (liquid, capacity)| invariants.with_capacity(liquid, capacity),
    );

    for tick in 0..300 {
        run_ticks(&mut first, 1, &invariants);
        run_ticks(&mut second, 1, &invariants);
        for pos in sealed.all() {
            assert_eq!(
                first.get(pos),
                second.get(pos),
                "tick {tick}: runs differ at {pos:?}"
            );
        }
    }
    // Liquids always sit below gases: no liquid Cell is left above a gas Cell.
    for pos in sealed.inside() {
        let below = CellPos::new(pos.x, pos.y - 1, pos.z);
        let is_liquid = liquids
            .iter()
            .any(|&(liquid, _)| first.get(pos).element == liquid);
        let gas_below = gases.contains(&first.get(below).element);
        assert!(!(is_liquid && gas_below), "liquid at {pos:?} rests on gas");
    }
}

// Cases the implementation revealed, beyond the eight tests in the plan.

#[test]
fn a_liquid_tops_up_a_partly_full_cell_of_the_same_liquid_below_it_and_mixes_its_heat() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let mut sim = Simulation::new(elements);
    let [below, above] = [CellPos::new(0, 0, 0), CellPos::new(0, 1, 0)];
    let sealed = SealedBox::build(&mut sim, wall, below, above);
    sim.set(below, cell(water, 600_000, 300.0));
    sim.set(above, cell(water, 700_000, 400.0));
    let invariants = Invariants::record(&sim, sealed.all()).with_capacity(water, FULL);

    run_ticks(&mut sim, 1, &invariants);

    // 400,000 g fall, filling the lower Cell: (600,000 g × 300 K + 400,000 g × 400 K)
    // / 1,000,000 g = 340 K. The rest stays where it was.
    let topped_up = sim.get(below);
    assert_eq!(topped_up.mass_grams, FULL);
    assert!(
        (topped_up.temperature_k - 340.0).abs() < 0.01,
        "{topped_up:?}"
    );
    assert_eq!(sim.get(above), cell(water, 300_000, 400.0));
    assert_at_rest(&mut sim, 20, &sealed.all(), &invariants);
}

#[test]
fn a_cell_over_capacity_sheds_its_excess_until_the_liquid_fills_whole_cells() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let mut sim = Simulation::new(elements);
    let column = column(6);
    let sealed = SealedBox::build(&mut sim, wall, column[0], column[5]);
    // Only a Phase Transition can do this in play (step 04); here it is set directly.
    sim.set(column[5], cell(water, 3 * FULL, 300.0));
    let invariants = Invariants::record(&sim, sealed.all());

    run_ticks(&mut sim, 30, &invariants);

    // Liquids do not compress: 3,000,000 g ends up as three full Cells.
    for &pos in &column[..3] {
        assert_eq!(sim.get(pos), cell(water, FULL, 300.0));
    }
    for &pos in &column[3..] {
        assert_eq!(
            sim.get(pos).element,
            ElementId::VACUUM,
            "{pos:?} still holds liquid"
        );
    }
}

#[test]
fn a_cell_over_capacity_sheds_its_excess_into_gas_through_displacement() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let gas = elements.add(test_gas("TestGas", 1.0));
    let mut sim = Simulation::new(elements);
    let column = column(3);
    let sealed = SealedBox::build(&mut sim, wall, column[0], column[2]);
    sim.set(column[0], cell(water, 1_200_000, 300.0));
    sim.set(column[1], cell(gas, 1_000, 300.0));
    sim.set(column[2], cell(gas, 1_000, 300.0));
    let invariants = Invariants::record(&sim, sealed.all());

    run_ticks(&mut sim, 1, &invariants);

    // The only way out is up, so all 200,000 g of excess go into the gas Cell, whose gas merges
    // into its own neighbour: 1000 g + 1000 g.
    assert_eq!(sim.get(column[0]), cell(water, FULL, 300.0));
    assert_eq!(sim.get(column[1]), cell(water, 200_000, 300.0));
    assert_eq!(sim.get(column[2]), cell(gas, 2_000, 300.0));
    assert_at_rest(&mut sim, 20, &sealed.all(), &invariants);
}

#[test]
fn a_cell_over_capacity_boxed_in_by_solids_stays_over_capacity() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let mut sim = Simulation::new(elements);
    let pos = CellPos::new(0, 0, 0);
    let sealed = SealedBox::build(&mut sim, wall, pos, pos);
    sim.set(pos, cell(water, 1_200_000, 300.0));
    let invariants = Invariants::record(&sim, sealed.all());

    // Compression is not modelled, so nothing can happen.
    assert_at_rest(&mut sim, 20, &sealed.all(), &invariants);
}

#[test]
fn several_cells_over_capacity_shedding_into_one_cell_never_fill_it_past_capacity() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let mut sim = Simulation::new(elements);
    let row = [0, 1, 2].map(|x| CellPos::new(x, 0, 0));
    let sealed = SealedBox::build(&mut sim, wall, row[0], row[2]);
    // Both ends hold far more than the middle Cell has room for.
    sim.set(row[0], cell(water, 1_900_000, 300.0));
    sim.set(row[2], cell(water, 1_900_000, 300.0));
    let invariants = Invariants::record(&sim, sealed.all());

    run_ticks(&mut sim, 1, &invariants);

    // Each end gets an equal half of the middle Cell's room: 2 × 500,000 g.
    assert_eq!(sim.get(row[1]), cell(water, FULL, 300.0));
    assert_eq!(sim.get(row[0]), cell(water, 1_400_000, 300.0));
    assert_eq!(sim.get(row[2]), cell(water, 1_400_000, 300.0));
}

#[test]
fn liquid_poured_into_a_box_of_gas_settles_level_beneath_it_and_comes_to_rest() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let gas = elements.add(test_gas("TestGas", 1.0));
    let mut sim = Simulation::new(elements);
    let sealed = SealedBox::build(&mut sim, wall, CellPos::new(0, 0, 0), CellPos::new(4, 5, 4));
    for pos in sealed.inside() {
        sim.set(pos, cell(gas, 1_000, 300.0));
    }
    // Two full Cells stacked in a top corner: 2,000,000 g over a 5 × 5 floor is 80,000 g a Cell.
    sim.set(CellPos::new(0, 5, 0), cell(water, FULL, 300.0));
    sim.set(CellPos::new(0, 4, 0), cell(water, FULL, 300.0));
    let invariants = Invariants::record(&sim, sealed.all()).with_capacity(water, FULL);

    // It comes to rest after about 220 Ticks; this leaves a wide margin.
    run_ticks(&mut sim, 400, &invariants);

    let (floor, above): (Vec<CellPos>, Vec<CellPos>) =
        sealed.inside().into_iter().partition(|pos| pos.y == 0);
    let grams: Vec<u32> = floor
        .iter()
        .map(|&pos| {
            assert_eq!(sim.get(pos).element, water, "{pos:?} holds no water");
            sim.get(pos).mass_grams
        })
        .collect();
    let (least, most) = (grams.iter().min().unwrap(), grams.iter().max().unwrap());
    assert!(
        most - least <= SPREADING_THRESHOLD,
        "the floor Cells hold from {least} g to {most} g"
    );
    for pos in above {
        assert_eq!(sim.get(pos).element, gas, "{pos:?} holds no gas");
    }
    assert_at_rest(&mut sim, 100, &sealed.all(), &invariants);
}

// Viscosity (step 45).

/// Water, as fluid as the simulation allows: Viscosity 1.
fn water() -> Element {
    test_liquid("TestWater", 1_000.0)
}

/// A liquid ten times as viscous as Water, with the same Density, so its Capacity is also `FULL`.
fn viscous() -> Element {
    test_liquid("TestLava", 1_000.0).viscosity(10.0)
}

/// A sealed corridor along x on y = 0, one Cell per entry of `grams`, each holding that many grams
/// of a liquid, or Vacuum where it is 0.
struct Corridor {
    sim: Simulation,
    cells: Vec<CellPos>,
    sealed: SealedBox,
    invariants: Invariants,
}

impl Corridor {
    fn new(liquid: Element, grams: &[u32]) -> Self {
        let mut elements = ElementTable::new();
        let wall = elements.add(test_wall());
        let liquid = elements.add(liquid);
        let mut sim = Simulation::new(elements);
        let cells: Vec<CellPos> = (0..grams.len() as i32)
            .map(|x| CellPos::new(x, 0, 0))
            .collect();
        let sealed = SealedBox::build(&mut sim, wall, cells[0], cells[cells.len() - 1]);
        for (&pos, &grams) in cells.iter().zip(grams) {
            if grams > 0 {
                sim.set(pos, cell(liquid, grams, 300.0));
            }
        }
        let invariants = Invariants::record(&sim, sealed.all()).with_capacity(liquid, FULL);
        Self {
            sim,
            cells,
            sealed,
            invariants,
        }
    }

    fn run_ticks(&mut self, ticks: usize) {
        run_ticks(&mut self.sim, ticks, &self.invariants);
    }

    fn assert_at_rest(&mut self, ticks: usize) {
        assert_at_rest(&mut self.sim, ticks, &self.sealed.all(), &self.invariants);
    }

    /// The Mass of each Cell along the corridor.
    fn grams(&self) -> Vec<u32> {
        self.cells
            .iter()
            .map(|&pos| self.sim.get(pos).mass_grams)
            .collect()
    }
}

#[test]
fn a_viscous_liquid_moves_a_tenth_as_much_sideways_per_tick() {
    let mut runny = Corridor::new(water(), &[200_000, 0]);
    let mut thick = Corridor::new(viscous(), &[200_000, 0]);

    runny.run_ticks(1);
    thick.run_ticks(1);

    // Water: 0.5 × 200,000 g ÷ 1 face = 100,000 g.
    assert_eq!(runny.grams(), [100_000, 100_000]);
    // Viscosity 10: 0.5 ÷ 10 = 0.05, and 0.05 × 200,000 g ÷ 1 face = 10,000 g.
    assert_eq!(thick.grams(), [190_000, 10_000]);
}

#[test]
fn a_viscous_pool_evens_out_within_itself_more_slowly() {
    let mut runny = Corridor::new(water(), &[200_000, 100_000]);
    let mut thick = Corridor::new(viscous(), &[200_000, 100_000]);

    runny.run_ticks(1);
    thick.run_ticks(1);

    // Water: 0.5 × (200,000 g − 100,000 g) ÷ 1 face = 50,000 g.
    assert_eq!(runny.grams(), [150_000, 150_000]);
    // Viscosity 10: 0.05 × 100,000 g ÷ 1 face = 5,000 g.
    assert_eq!(thick.grams(), [195_000, 105_000]);
}

#[test]
fn a_viscous_edge_stops_in_a_thicker_layer() {
    let mut runny = Corridor::new(water(), &[90_000, 0, 0]);
    let mut thick = Corridor::new(viscous(), &[90_000, 0, 0]);

    runny.run_ticks(1);

    // 90,000 g is at least Water's threshold of 1% of FULL = 10,000 g, so its edge advances.
    let advanced = runny.grams()[1];
    assert!(
        advanced > 0,
        "Water's edge didn't advance: {:?}",
        runny.grams()
    );
    // It is under the viscous liquid's threshold of 1% × 10 = 10% of FULL = 100,000 g, so
    // nothing ever leaves x = 0.
    thick.assert_at_rest(50);
    assert_eq!(thick.grams(), [90_000, 0, 0]);
}

#[test]
fn a_viscous_liquid_falls_one_cell_per_tick_like_water() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let lava = elements.add(viscous());
    let mut sim = Simulation::new(elements);
    let column = column(8);
    let sealed = SealedBox::build(&mut sim, wall, column[0], column[7]);
    sim.set(column[7], cell(lava, 500_000, 300.0));
    let invariants = Invariants::record(&sim, sealed.all()).with_capacity(lava, FULL);

    // From y = 7 to y = 0 is seven Cells, one per Tick, as in
    // `a_liquid_in_a_sealed_column_of_vacuum_ends_up_at_the_bottom`.
    run_ticks(&mut sim, 6, &invariants);
    assert_eq!(sim.get(column[0]).element, ElementId::VACUUM);
    run_ticks(&mut sim, 1, &invariants);
    assert_eq!(sim.get(column[0]), cell(lava, 500_000, 300.0));
}

/// Drops two full Cells of `liquid` into a top corner of the sealed 5 × 4 × 5 box from
/// `liquid_in_a_flat_bottomed_sealed_box_settles_into_a_level_layer`, checks that it all ends up
/// on the floor and comes to rest, and returns how many floor Cells it covers.
fn floor_cells_covered_by_a_settled_pool_of(liquid: Element) -> usize {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let liquid = elements.add(liquid);
    let mut sim = Simulation::new(elements);
    let sealed = SealedBox::build(&mut sim, wall, CellPos::new(0, 0, 0), CellPos::new(4, 3, 4));
    sim.set(CellPos::new(0, 3, 0), cell(liquid, FULL, 300.0));
    sim.set(CellPos::new(0, 2, 0), cell(liquid, FULL, 300.0));
    let invariants = Invariants::record(&sim, sealed.all()).with_capacity(liquid, FULL);

    run_ticks(&mut sim, 3_000, &invariants);

    let (floor, above): (Vec<CellPos>, Vec<CellPos>) =
        sealed.inside().into_iter().partition(|pos| pos.y == 0);
    for pos in above {
        assert_eq!(
            sim.get(pos).element,
            ElementId::VACUUM,
            "{pos:?} still holds liquid"
        );
    }
    assert_at_rest(&mut sim, 100, &sealed.all(), &invariants);
    floor
        .into_iter()
        .filter(|&pos| sim.get(pos).element == liquid)
        .count()
}

#[test]
fn a_viscous_pool_covers_less_floor_than_water_and_comes_to_rest() {
    let runny = floor_cells_covered_by_a_settled_pool_of(water());
    let thick = floor_cells_covered_by_a_settled_pool_of(viscous());

    assert_eq!(runny, 25, "Water should cover the whole 5 × 5 floor");
    // The viscous pool's edge advances only from a Cell holding at least 10% of FULL = 100,000 g,
    // and 2,000,000 g ÷ 25 Cells = 80,000 g, so it can't cover the whole floor. The exact count
    // depends on rounding: it measured 22 Cells of about 91,000 g each, at rest after 1,367
    // Ticks (Water: after 200).
    assert!(thick < 25, "the viscous pool covers {thick} floor Cells");
}

// Falling (step 47): the rule the renderer draws rain by.

#[test]
fn a_liquid_is_falling_into_vacuum_gas_lighter_liquid_or_a_part_full_cell_of_its_own() {
    let mut elements = ElementTable::new();
    let water = elements.add(test_liquid("Water", 1_000.0));
    let oil = elements.add(test_liquid("Oil", 800.0));
    let granite = elements.add(test_wall());
    let oxygen = elements.add(test_gas("Oxygen", 1.43));
    let above = cell(water, 400_000, 300.0);

    // Room below, or a Cell it sinks through.
    for below in [
        Cell::VACUUM,
        cell(oxygen, 1_430, 300.0),
        cell(oil, 800_000, 300.0),
        // 1,000,000 − 500,000 = 500,000 g of room.
        cell(water, 500_000, 300.0),
    ] {
        assert!(is_falling(above, below, &elements), "over {below:?}");
    }
    // No room, and nothing to sink through: a full Cell of its own, a solid, and, for Oil, the
    // denser Water.
    for (liquid, below) in [
        (above, cell(water, FULL, 300.0)),
        (above, cell(granite, 2_000_000, 300.0)),
        (cell(oil, 400_000, 300.0), cell(water, FULL, 300.0)),
    ] {
        assert!(!is_falling(liquid, below, &elements), "{liquid:?} over {below:?}");
    }
    // Falling is about liquid only: a gas over Vacuum isn't.
    assert!(!is_falling(cell(oxygen, 1_430, 300.0), Cell::VACUUM, &elements));
}

#[test]
fn a_falling_cell_moves_mass_down_in_the_next_tick() {
    // What lies at y = 2 under 400,000 g of Water at y = 3, and whether the Water moves down into
    // it.
    for (below, falls) in [
        (None, true),
        (Some(500_000), true),
        (Some(FULL), false),
    ] {
        let mut elements = ElementTable::new();
        let wall = elements.add(test_wall());
        let water = elements.add(test_liquid("TestWater", 1_000.0));
        let mut sim = Simulation::new(elements);
        let column = column(5);
        let sealed = SealedBox::build(&mut sim, wall, column[0], column[4]);
        // Fill the Cells under y = 2, so the Water there rests on Water.
        for &pos in &column[..2] {
            sim.set(pos, cell(water, FULL, 300.0));
        }
        if let Some(grams) = below {
            sim.set(column[2], cell(water, grams, 300.0));
        }
        sim.set(column[3], cell(water, 400_000, 300.0));
        let invariants = Invariants::record(&sim, sealed.all()).with_capacity(water, FULL);
        let before = sim.get(column[2]).mass_grams;

        assert_eq!(
            is_falling(sim.get(column[3]), sim.get(column[2]), sim.elements()),
            falls,
            "over {below:?}"
        );
        run_ticks(&mut sim, 1, &invariants);
        assert_eq!(
            sim.get(column[2]).mass_grams > before,
            falls,
            "over {below:?}"
        );
    }
}
