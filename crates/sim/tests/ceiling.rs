//! The world's ceiling is sealed (`docs/plans/56-seal-the-ceiling.md`): gas that rises to the top
//! layer, y = 255, gathers there and keeps every gram, and nothing is ever stored above it.

mod common;

use common::*;
use sim::{Bounds, CHUNK_SIZE, Cell, CellPos, ElementTable, SimSettings, Simulation, WORLD_TOP_Y};

/// A walled column of `TestGas`, 10,000 g in each Cell from y = 250 up to the world's top layer,
/// y = 255, with the focus beside it. The wall Cells at y = 256 would lie outside the world, so
/// `set` ignores them: above the column there is only the ceiling.
struct Column {
    sim: Simulation,
    cells: Vec<CellPos>,
    invariants: Invariants,
}

impl Column {
    fn build() -> Self {
        let mut elements = ElementTable::new();
        let wall = elements.add(test_wall());
        let gas = elements.add(test_gas("TestGas", 1.0));
        let mut sim = Simulation::new(elements);
        // The world's top layer is y = 255, in Chunk layer 7 (y = 224 to 255). Focused near it,
        // the Active Region reaches the top of the world.
        sim.focus_on(CellPos::new(0, 250, 0));
        assert_eq!(sim.active_region().max().y, 7);
        let cells: Vec<CellPos> = (250..=255).map(|y| CellPos::new(0, y, 0)).collect();
        let sealed = SealedBox::build(&mut sim, wall, cells[0], cells[5]);
        for &pos in &cells {
            sim.set(pos, cell(gas, 10_000, 300.0));
        }
        assert_eq!(sim.get(CellPos::new(0, WORLD_TOP_Y, 0)), Cell::VACUUM);
        let invariants = Invariants::record(&sim, sealed.all());
        Self {
            sim,
            cells,
            invariants,
        }
    }

    fn grams(&self) -> Vec<u32> {
        self.cells
            .iter()
            .map(|&pos| self.sim.get(pos).mass_grams)
            .collect()
    }
}

/// Checks that no Chunk is stored, active or Dormant, beyond the sandbox's vertical limits.
fn assert_nothing_stored_beyond_the_limits(sim: &Simulation) {
    let layers = Bounds::INFINITE.chunk_layers();
    for chunk in sim.checkpoint().chunks.keys() {
        assert!(
            layers.contains(&chunk.y),
            "{chunk:?} is stored, outside Chunk layers {layers:?}"
        );
    }
}

#[test]
fn gas_in_the_top_layer_stays_and_keeps_every_gram() {
    let mut column = Column::build();

    run_ticks(&mut column.sim, 200, &column.invariants);

    // Every Cell held the same, so nothing flowed, and nothing left through the ceiling.
    assert_eq!(column.grams(), vec![10_000; 6]);
    // 6 Cells × 10,000 g.
    let total: u64 = column.grams().iter().map(|&grams| u64::from(grams)).sum();
    assert_eq!(total, 60_000);
}

#[test]
fn rising_gas_gathers_under_the_ceiling() {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let gas = elements.add(test_gas("TestGas", 0.09));
    let mut sim = Simulation::new(elements);
    sim.focus_on(CellPos::new(0, 240, 0));
    // A 1 × 32 × 1 shaft filling Chunk layer 7 from bottom to top, y = 224 to 255. Its top wall
    // would lie outside the world, so the ceiling closes it.
    let shaft = SealedBox::build(
        &mut sim,
        wall,
        CellPos::new(0, 224, 0),
        CellPos::new(0, 255, 0),
    );
    sim.set(CellPos::new(0, 224, 0), cell(gas, 50_000, 300.0));
    let invariants = Invariants::record(&sim, shaft.all());
    let inside = shaft.inside();

    // Gas spreads up the shaft until every step is too small to move a whole gram (ADR 0004).
    // That takes about 3,600 Ticks: spreading up 32 Cells is slow.
    let mut before: Vec<Cell> = inside.iter().map(|&pos| sim.get(pos)).collect();
    let mut at_rest = false;
    for tick in 0..5_000 {
        sim.tick();
        invariants.check(&sim, tick);
        let now: Vec<Cell> = inside.iter().map(|&pos| sim.get(pos)).collect();
        if now == before {
            at_rest = true;
            break;
        }
        before = now;
    }
    assert!(at_rest, "the gas was still moving after 5,000 Ticks");
    assert_at_rest(&mut sim, 50, &inside, &invariants);

    // All 50,000 g are still in the shaft, some of it in the top layer, and none above it.
    let grams: u64 = inside
        .iter()
        .map(|&pos| u64::from(sim.get(pos).mass_grams))
        .sum();
    assert_eq!(grams, 50_000);
    assert_eq!(sim.get(CellPos::new(0, 255, 0)).element, gas);
    // At rest, each Cell holds less than 8 g more than the one above it: inside the shaft a Cell
    // has 2 open faces, and 0.25 × 7 g / 2 = 0.875 g rounds down to nothing.
    for pair in inside.windows(2) {
        let (below, above) = (sim.get(pair[0]).mass_grams, sim.get(pair[1]).mass_grams);
        assert!(
            below >= above && below - above < 8,
            "{pair:?}: {below} g under {above} g"
        );
    }
    assert_eq!(sim.get(CellPos::new(0, WORLD_TOP_Y, 0)), Cell::VACUUM);
    // Chunk layer 8 would start at y = 256.
    assert!(
        sim.checkpoint()
            .chunks
            .keys()
            .all(|chunk| chunk.y < WORLD_TOP_Y / CHUNK_SIZE as i32),
        "a Chunk above the world's top is stored"
    );
}

#[test]
fn a_focus_far_above_the_world_stores_nothing_above_its_top() {
    // The player of the reproduction flew up to y ≈ 400 beside Steam under the ceiling.
    let mut column = Column::build();

    for y in [300, 400, 500] {
        column.sim.focus_on(CellPos::new(0, y, 0));
        // At y = 300 the best-centred 2-layer box is Chunk layers 8 and 9, y = 256 to 319: all
        // of it above the world's top layer, Chunk layer 7. Higher up, still more so.
        assert!(
            column.sim.active_region().is_empty(),
            "focus at y = {y}: {:?}",
            column.sim.active_region()
        );
        run_ticks(&mut column.sim, 50, &column.invariants);
        assert_nothing_stored_beyond_the_limits(&column.sim);
        assert_eq!(column.grams(), vec![10_000; 6], "focus at y = {y}");
    }

    column.sim.focus_on(CellPos::new(0, 250, 0));
    assert_eq!(column.sim.active_region().max().y, 7);
    run_ticks(&mut column.sim, 50, &column.invariants);
    assert_eq!(column.grams(), vec![10_000; 6]);
    assert_nothing_stored_beyond_the_limits(&column.sim);
}

#[test]
fn a_settings_file_naming_the_retired_gas_escape_fraction_still_reads() {
    // Settings files and World saves written before step 56 name it.
    let settings: SimSettings =
        ron::from_str("(gas_escape_fraction: 0.01, conduction_multiplier: 2.0)")
            .expect("the retired key is accepted");
    assert_eq!(
        settings,
        SimSettings {
            conduction_multiplier: 2.0,
            ..SimSettings::default()
        }
    );
    // Written by name, as `SimSettings(…)`, it reads too.
    let named: SimSettings = ron::from_str("SimSettings(gas_escape_fraction: 0.01)")
        .expect("the struct's own name is accepted");
    assert_eq!(named, SimSettings::default());

    let written = ron::to_string(&SimSettings::default()).expect("settings can be written");
    assert!(!written.contains("gas_escape"), "{written}");
    // What is written reads back the same.
    assert_eq!(
        ron::from_str::<SimSettings>(&written),
        Ok(SimSettings::default())
    );

    // Any other unknown key is still refused.
    assert!(ron::from_str::<SimSettings>("(gas_scape: 1.0)").is_err());
}
