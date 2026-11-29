//! Ticks across a Planet's seams (`docs/plans/27-wrapped-simulation.md`): where the Chunks on
//! both sides of a seam are active, their Cells exchange Mass and heat as ordinary neighbours.
//!
//! Each flow test builds the same sealed fixture twice in one simulation: once straddling a seam,
//! and once straddling an interior Chunk border, 32 Cells along. A fixture is a corridor one Cell
//! wide and tall, so Mass and heat have a single path, from its first half into its second. The
//! two copies must agree, Cell for Cell, after every Tick. No input ties: every flow rule's
//! tie-break is seeded by Cell position, which differs between the copies.

mod common;

use common::*;
use sim::{Bounds, Cell, CellPos, ElementId, ElementTable, Simulation};

/// The prototype Planet's size: 16 Chunks of 32 Cells along x and z, so 512 Cells around.
const PLANET: Bounds = Bounds::wrapped(16, 16);

/// Where the seam runs: canonical 0 along its axis, so the Cells before it are 508 to 511.
const SEAM: i32 = 0;
/// An interior Chunk border, between Chunks 0 and 1.
const INTERIOR: i32 = 32;
/// Along the other horizontal axis, where each copy's corridor runs. Both lie in Chunk 0, so the
/// copies sit alike within their Chunks.
const SEAM_LANE: i32 = 5;
const INTERIOR_LANE: i32 = 20;
/// The corridor's height, inside Chunk 0's layer.
const Y: i32 = 1;
/// The corridor runs from 4 Cells before its border to 3 Cells past it.
const FIRST: i32 = -4;
const LAST: i32 = 3;

/// A horizontal axis a seam runs across.
#[derive(Clone, Copy, Debug)]
enum Axis {
    X,
    Z,
}

impl Axis {
    /// The Cell `along` Cells past `border` along this axis, at height `y`, and at `lane` along
    /// the other horizontal axis.
    fn at(self, border: i32, along: i32, y: i32, lane: i32) -> CellPos {
        match self {
            Axis::X => CellPos::new(border + along, y, lane),
            Axis::Z => CellPos::new(lane, y, border + along),
        }
    }
}

/// One copy of the fixture: its corridor across `border`.
#[derive(Clone, Copy, Debug)]
struct Copy {
    axis: Axis,
    border: i32,
    lane: i32,
}

impl Copy {
    fn seam(axis: Axis) -> Self {
        Copy {
            axis,
            border: SEAM,
            lane: SEAM_LANE,
        }
    }

    fn interior(axis: Axis) -> Self {
        Copy {
            axis,
            border: INTERIOR,
            lane: INTERIOR_LANE,
        }
    }

    /// The corridor's Cell `along` Cells past the border.
    fn cell(self, along: i32) -> CellPos {
        self.axis.at(self.border, along, Y, self.lane)
    }

    /// The corridor and its walls: `(along, dy, dlane)` offsets with the Cell each names.
    fn all(self) -> Vec<((i32, i32, i32), CellPos)> {
        let mut cells = Vec::new();
        for along in FIRST - 1..=LAST + 1 {
            for dy in -1..=1 {
                for dlane in -1..=1 {
                    let pos = self.axis.at(self.border, along, Y + dy, self.lane + dlane);
                    cells.push(((along, dy, dlane), pos));
                }
            }
        }
        cells
    }

    /// Builds the corridor, sealed by `wall` all round: `first_half` in each Cell before the
    /// border, and `second_half` in each Cell past it.
    fn build(self, sim: &mut Simulation, wall: ElementId, first_half: Cell, second_half: Cell) {
        for ((along, dy, dlane), pos) in self.all() {
            let inside = (FIRST..=LAST).contains(&along) && dy == 0 && dlane == 0;
            let cell = match (inside, along < 0) {
                (false, _) => cell(wall, 1_000, 300.0),
                (true, true) => first_half,
                (true, false) => second_half,
            };
            sim.set(pos, cell);
        }
    }
}

/// A Planet of nothing but Vacuum, focused on the corner, so the default Active Region, Chunks −2
/// to 1 along x and z, straddles both seams and holds both copies.
fn planet(elements: ElementTable) -> Simulation {
    Simulation::with_bounds(elements, Box::new(VacuumSource), PLANET)
}

/// Every Cell of both copies of the fixture across `axis`.
fn fixture_cells(axis: Axis) -> Vec<CellPos> {
    [Copy::seam(axis), Copy::interior(axis)]
        .into_iter()
        .flat_map(|copy| copy.all().into_iter().map(|(_, pos)| pos))
        .collect()
}

/// Asserts that the copy across the seam holds what the interior copy holds, Cell for Cell:
/// the same Element and Mass, and the same temperature to within 0.001 K. Arrivals at a Cell mix
/// their heat in the order of their sources' canonical addresses, which the two copies list in
/// different orders, so rounding may differ in the last bit of a temperature.
#[track_caller]
fn assert_copies_agree(sim: &Simulation, axis: Axis, tick: usize) {
    let (seam, interior) = (Copy::seam(axis), Copy::interior(axis));
    for ((offset, at_seam), (_, inside)) in seam.all().into_iter().zip(interior.all()) {
        let (a, b) = (sim.get(at_seam), sim.get(inside));
        assert!(
            a.element == b.element
                && a.mass_grams == b.mass_grams
                && (a.temperature_k - b.temperature_k).abs() <= 0.001,
            "{axis:?}, tick {tick}, at {offset:?}: {a:?} across the seam, {b:?} inside"
        );
    }
}

#[test]
fn gas_crosses_each_seam_as_it_crosses_an_interior_chunk_border() {
    for axis in [Axis::X, Axis::Z] {
        let mut elements = ElementTable::new();
        let wall = elements.add(test_wall());
        let gas = elements.add(test_gas("TestGas", 1.0));
        let mut sim = planet(elements);
        for copy in [Copy::seam(axis), Copy::interior(axis)] {
            copy.build(&mut sim, wall, cell(gas, 10_000, 300.0), Cell::VACUUM);
        }
        let invariants = Invariants::record(&sim, fixture_cells(axis));

        for tick in 0..40 {
            run_ticks(&mut sim, 1, &invariants);
            assert_copies_agree(&sim, axis, tick);
        }

        // Gas has crossed the seam and reached the corridor's far end, 3 Cells past it.
        let seam = Copy::seam(axis);
        for along in [0, LAST] {
            let far = sim.get(seam.cell(along));
            assert_eq!(far.element, gas, "{axis:?}: {far:?} at {along}");
        }
        // 4 Cells of 10,000 g, now spread over all 8 of them, and none lost.
        let corridor: Vec<CellPos> = (FIRST..=LAST).map(|along| seam.cell(along)).collect();
        assert_eq!(grams_by_element(&sim, &corridor)[&gas], 40_000);
    }
}

#[test]
fn water_crosses_each_seam_as_it_crosses_an_interior_chunk_border() {
    for axis in [Axis::X, Axis::Z] {
        let mut elements = ElementTable::new();
        let wall = elements.add(test_wall());
        let water = elements.add(test_liquid("TestWater", 1_000.0));
        let mut sim = planet(elements);
        // Full Cells before the border, Vacuum past it. The corridor's floor is wall, so the
        // Water can't fall: it can only spread along the corridor, across the border.
        for copy in [Copy::seam(axis), Copy::interior(axis)] {
            copy.build(&mut sim, wall, cell(water, 1_000_000, 300.0), Cell::VACUUM);
        }
        let invariants =
            Invariants::record(&sim, fixture_cells(axis)).with_capacity(water, 1_000_000);

        for tick in 0..40 {
            run_ticks(&mut sim, 1, &invariants);
            assert_copies_agree(&sim, axis, tick);
        }

        // Water has crossed the seam and reached the corridor's far end.
        let seam = Copy::seam(axis);
        for along in [0, LAST] {
            let far = sim.get(seam.cell(along));
            assert_eq!(far.element, water, "{axis:?}: {far:?} at {along}");
        }
        let corridor: Vec<CellPos> = (FIRST..=LAST).map(|along| seam.cell(along)).collect();
        assert_eq!(grams_by_element(&sim, &corridor)[&water], 4_000_000);
    }
}

#[test]
fn heat_crosses_each_seam_as_it_crosses_an_interior_chunk_border() {
    for axis in [Axis::X, Axis::Z] {
        let mut elements = ElementTable::new();
        let wall = elements.add(test_wall());
        let conductor = elements.add(test_conductor());
        let mut sim = planet(elements);
        // A bar of the conductor, hot before the border and cold past it, in walls that conduct
        // no heat, so heat has one path: along the bar, across the border.
        let (hot, cold) = (cell(conductor, 1_000, 400.0), cell(conductor, 1_000, 300.0));
        for copy in [Copy::seam(axis), Copy::interior(axis)] {
            copy.build(&mut sim, wall, hot, cold);
        }
        let invariants = Invariants::record(&sim, fixture_cells(axis));
        let seam = Copy::seam(axis);
        let bar: Vec<CellPos> = (FIRST..=LAST).map(|along| seam.cell(along)).collect();
        let heat = |sim: &Simulation| -> f64 {
            // Every Cell holds 1,000 g at 1 J/(g·K): 1,000 J per kelvin.
            bar.iter()
                .map(|&pos| f64::from(sim.get(pos).temperature_k) * 1_000.0)
                .sum()
        };
        let heat_at_start = heat(&sim);

        for tick in 0..20 {
            run_ticks(&mut sim, 1, &invariants);
            assert_copies_agree(&sim, axis, tick);
        }

        // The first Cell past the seam has warmed, and the last before it cooled.
        let (before, past) = (sim.get(seam.cell(-1)), sim.get(seam.cell(0)));
        assert!(past.temperature_k > 310.0, "{axis:?}: {past:?}");
        assert!(before.temperature_k < 390.0, "{axis:?}: {before:?}");
        // No heat left the bar: 4 Cells at 400 K and 4 at 300 K hold 2,800,000 J; f32
        // temperatures keep that to within a few joules.
        assert!(
            (heat(&sim) - heat_at_start).abs() < 5.0,
            "{axis:?}: {} J before, {} J after",
            heat_at_start,
            heat(&sim)
        );
    }
}

#[test]
fn exchange_across_a_seam_stops_while_the_far_side_is_dormant_and_resumes_as_it_was_left() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let gas = elements.add(test_gas("TestGas", 1.0));
    let mut sim = planet(elements);
    let seam = Copy::seam(Axis::X);
    seam.build(&mut sim, wall, cell(gas, 100_000, 300.0), Cell::VACUUM);
    let fixture: Vec<CellPos> = seam.all().into_iter().map(|(_, pos)| pos).collect();
    let invariants = Invariants::record(&sim, fixture);
    let (before, past): (Vec<CellPos>, Vec<CellPos>) = (
        (FIRST..0).map(|along| seam.cell(along)).collect(),
        (0..=LAST).map(|along| seam.cell(along)).collect(),
    );
    let grams_past = |sim: &Simulation| grams_by_element(sim, &past).get(&gas).copied();
    let cells = |sim: &Simulation, side: &[CellPos]| -> Vec<Cell> {
        side.iter().map(|&pos| sim.get(pos)).collect()
    };
    // The Chunk before the X seam, by its canonical address: x = 480 to 511.
    let far_chunk = sim::ChunkPos::new(15, 0, 0);

    for crossing in 0..3 {
        // With the focus at the corner, the Active Region, Chunks −2 to 1, holds both sides.
        sim.focus_on(CellPos::new(0, 0, 0));
        assert!(sim.active_region().contains(far_chunk));
        let crossed = grams_past(&sim).unwrap_or(0);
        run_ticks(&mut sim, 2, &invariants);
        let now = grams_past(&sim).unwrap_or(0);
        assert!(
            now > crossed,
            "crossing {crossing}: {crossed} g past the seam, then {now} g"
        );

        // The focus moves 64 Cells along +x, and the Active Region with it, to Chunks 0 to 3:
        // the Chunk before the seam is Dormant.
        sim.focus_on(CellPos::new(64, 0, 0));
        assert!(!sim.active_region().contains(far_chunk));
        assert!(sim.active_region().contains(sim::ChunkPos::new(0, 0, 0)));
        let (left, crossed) = (cells(&sim, &before), grams_past(&sim));
        run_ticks(&mut sim, 5, &invariants);
        // Nothing crosses the seam, now the Active Region's sealed edge, either way, and the
        // Dormant side's time is stopped.
        assert_eq!(grams_past(&sim), crossed, "crossing {crossing}");
        assert_eq!(cells(&sim, &before), left, "crossing {crossing}");

        // Back at the corner, the far side rejoins exactly as it was left.
        sim.focus_on(CellPos::new(0, 0, 0));
        assert_eq!(cells(&sim, &before), left, "crossing {crossing}");
    }
    // And exchange carries on until the corridor's 400,000 g lie evenly on both sides.
    run_ticks(&mut sim, 200, &invariants);
    let past = grams_past(&sim).expect("gas past the seam");
    assert!(
        (190_000..=210_000).contains(&past),
        "{past} g past the seam"
    );
}

#[test]
fn a_tick_across_the_seams_gives_the_same_result_on_one_thread_or_several() {
    let runs: Vec<(Simulation, Vec<CellPos>)> =
        [1, 4].into_iter().map(seam_fixtures_on_threads).collect();
    let [(mut one, cells), (mut several, _)] = <[_; 2]>::try_from(runs).ok().unwrap();
    let invariants = Invariants::record(&one, cells.clone());

    for tick in 0..30 {
        run_ticks(&mut one, 1, &invariants);
        run_ticks(&mut several, 1, &invariants);
        for &pos in &cells {
            assert_eq!(one.get(pos), several.get(pos), "tick {tick}, at {pos:?}");
        }
    }
}

/// A Planet split across `threads`, with something crossing each seam: gas across the X seam,
/// Water across the Z seam, heat across the X seam, and two gases settling into layers in a box
/// around the corner, which takes Displacement and its tie-breaks across both seams. Returns
/// every Cell of the fixtures.
fn seam_fixtures_on_threads(threads: usize) -> (Simulation, Vec<CellPos>) {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let light = elements.add(test_gas("TestLight", 1.0));
    let heavy = elements.add(test_gas("TestHeavy", 2.0));
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let conductor = elements.add(test_conductor());
    let mut sim = planet(elements);
    sim.set_threads(threads);
    let corridors = [
        (Axis::X, 5, cell(light, 10_000, 300.0), Cell::VACUUM),
        (Axis::Z, 12, cell(water, 1_000_000, 300.0), Cell::VACUUM),
        (
            Axis::X,
            20,
            cell(conductor, 1_000, 400.0),
            cell(conductor, 1_000, 300.0),
        ),
    ];
    let mut cells = Vec::new();
    for (axis, lane, first_half, second_half) in corridors {
        let copy = Copy {
            axis,
            border: SEAM,
            lane,
        };
        copy.build(&mut sim, wall, first_half, second_half);
        cells.extend(copy.all().into_iter().map(|(_, pos)| pos));
    }
    let corner = SealedBox::build(
        &mut sim,
        wall,
        CellPos::new(-2, 1, -2),
        CellPos::new(1, 2, 1),
    );
    for pos in corner.inside() {
        let gas = if pos.x < 0 {
            cell(heavy, 20_000, 310.0)
        } else {
            cell(light, 5_000, 290.0)
        };
        sim.set(pos, gas);
    }
    cells.extend(corner.all());
    (sim, cells)
}

/// A solid that conducts heat well: across one face, with the default multiplier of 1, a 100 K
/// difference moves 100 W/(m·K) × 0.2 s × 100 K = 2,000 J per Tick, 2 K for a Cell of 1,000 g.
fn test_conductor() -> sim::Element {
    sim::Element::new("TestConductor")
        .density(1_000.0)
        .specific_heat(1.0)
        .conductivity(100.0)
}

/// Every Chunk is all Vacuum.
struct VacuumSource;

impl sim::ChunkSource for VacuumSource {
    fn generate(&self, _: sim::ChunkPos) -> Vec<Cell> {
        vec![Cell::VACUUM; sim::CHUNK_SIZE.pow(3)]
    }
}
