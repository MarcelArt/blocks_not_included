//! A Tick run one stage at a time (`docs/plans/66-tick-in-stages.md`, ADR 0008): Edits applied
//! between two stages take part in the stages still to run.

mod common;

use common::*;
use sim::{Cell, CellPos, ChunkPos, Edit, Element, ElementId, ElementTable, Simulation};

/// How many stages a Tick runs: heat; gas layering and Displacement; gas spreading; liquid; then
/// Loose solids, Phase Transitions and settling.
const STAGES: usize = 5;

/// Begins a Tick and runs its first `stages` stages, checking none of them finishes it.
fn begin_and_run(sim: &mut Simulation, stages: usize) {
    sim.begin_tick();
    for stage in 0..stages {
        assert!(!sim.advance_tick(), "stage {stage} finished the Tick early");
    }
}

/// Runs the rest of the Tick in progress.
fn finish(sim: &mut Simulation) {
    while !sim.advance_tick() {}
}

/// A wall and one gas.
fn wall_and_gas() -> (ElementTable, ElementId, ElementId) {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let gas = elements.add(test_gas("TestGas", 1.0));
    (elements, wall, gas)
}

/// A sealed 5 × 1 × 1 box of Vacuum, from (0, 0, 0) to (4, 0, 0).
fn empty_box() -> (Simulation, SealedBox, ElementId) {
    let (elements, wall, gas) = wall_and_gas();
    let mut sim = Simulation::new(elements);
    let sealed = SealedBox::build(&mut sim, wall, CellPos::new(0, 0, 0), CellPos::new(4, 0, 0));
    (sim, sealed, gas)
}

#[test]
fn a_tick_runs_in_five_stages_and_counts_once_the_last_one_finishes() {
    let (mut sim, _, gas) = empty_box();
    sim.set(CellPos::new(2, 0, 0), cell(gas, 100_000, 300.0));
    assert!(!sim.is_mid_tick());

    sim.begin_tick();
    for stage in 0..STAGES - 1 {
        assert!(!sim.advance_tick(), "stage {stage} finished the Tick");
        assert!(sim.is_mid_tick());
        assert_eq!(sim.stats().tick_count, 0, "after stage {stage}");
    }
    assert!(sim.advance_tick(), "the last stage finishes the Tick");

    assert!(!sim.is_mid_tick());
    assert_eq!(sim.stats().tick_count, 1);
}

/// A solid that conducts heat well: 1000 g of it holds 1000 J/K.
fn test_rock() -> Element {
    Element::new("TestRock")
        .density(1_000.0)
        .specific_heat(1.0)
        .conductivity(100.0)
}

/// A sealed box where every phenomenon has something to do: two gases layering and spreading,
/// Water falling and spreading, Sand falling, and heat flowing through rock.
fn busy_box() -> Simulation {
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let light = elements.add(test_gas("TestLightGas", 1.0));
    let heavy = elements.add(test_gas("TestHeavyGas", 2.0));
    let water = elements.add(test_liquid("TestWater", 1_000.0));
    let rock = elements.add(test_rock());
    let sand = elements.add(
        Element::new("TestSand")
            .density(1_600.0)
            .specific_heat(0.8)
            .loose(true),
    );
    let mut sim = Simulation::new(elements);
    SealedBox::build(&mut sim, wall, CellPos::new(0, 0, 0), CellPos::new(7, 4, 2));
    for (i, pos) in cuboid(CellPos::new(0, 0, 0), CellPos::new(1, 3, 2))
        .into_iter()
        .enumerate()
    {
        sim.set(pos, cell(light, 2_000 + 37 * i as u32, 300.0));
    }
    sim.set(CellPos::new(0, 4, 0), cell(heavy, 5_000, 300.0));
    sim.set(CellPos::new(6, 4, 1), cell(water, 1_000_000, 290.0));
    sim.set(CellPos::new(4, 4, 1), cell(sand, 1_600_000, 300.0));
    sim.set(CellPos::new(3, 0, 0), cell(rock, 1_000, 600.0));
    sim.set(CellPos::new(3, 0, 1), cell(rock, 1_000, 300.0));
    sim
}

/// A Cell's Element, Mass, and temperature by its bits, so equal means identical.
type CellBits = (ElementId, u32, u32);

/// Every Cell of every Chunk of the Active Region.
fn every_cell(sim: &Simulation) -> Vec<(ChunkPos, Vec<CellBits>)> {
    sim.active_region()
        .chunks()
        .filter_map(|chunk| {
            let cells = sim.chunk_cells(chunk)?;
            let cells = cells
                .iter()
                .map(|cell: &Cell| (cell.element, cell.mass_grams, cell.temperature_k.to_bits()))
                .collect();
            Some((chunk, cells))
        })
        .collect()
}

#[test]
fn stepping_a_tick_stage_by_stage_gives_the_same_cells_as_tick() {
    let (mut whole, mut staged) = (busy_box(), busy_box());
    whole.take_changed_chunks();
    staged.take_changed_chunks();

    for tick in 0..10 {
        whole.tick();
        staged.begin_tick();
        finish(&mut staged);

        assert!(
            every_cell(&whole) == every_cell(&staged),
            "Tick {tick}: the Cells differ"
        );
        assert_eq!(whole.stats(), staged.stats(), "Tick {tick}");
        assert_eq!(
            whole.take_changed_chunks(),
            staged.take_changed_chunks(),
            "Tick {tick}"
        );
    }
}

#[test]
fn gas_placed_after_the_heat_stage_spreads_in_that_same_tick() {
    let (mut sim, _, gas) = empty_box();
    let centre = CellPos::new(2, 0, 0);
    let before = sim.total_mass_grams();

    begin_and_run(&mut sim, 1);
    sim.apply(Edit::Place {
        pos: centre,
        cell: cell(gas, 100_000, 300.0),
    });
    finish(&mut sim);

    // The centre has two open faces, and so has each Vacuum neighbour, so it moves
    // 100,000 g × 0.25 / 2 = 12,500 g to either side, and keeps 75,000 g.
    assert_eq!(sim.get(centre), cell(gas, 75_000, 300.0));
    for x in [1, 3] {
        assert_eq!(sim.get(CellPos::new(x, 0, 0)), cell(gas, 12_500, 300.0));
    }
    // The Edit added exactly what it placed, and the stages after it kept every gram.
    assert_eq!(sim.total_mass_grams(), before + 100_000);
}

#[test]
fn gas_placed_after_both_gas_stages_waits_for_the_next_tick() {
    let (mut sim, _, gas) = empty_box();
    let centre = CellPos::new(2, 0, 0);
    let placed = cell(gas, 100_000, 300.0);

    begin_and_run(&mut sim, 3);
    sim.apply(Edit::Place {
        pos: centre,
        cell: placed,
    });
    finish(&mut sim);

    assert_eq!(sim.get(centre), placed);
    for x in [1, 3] {
        assert_eq!(sim.get(CellPos::new(x, 0, 0)), Cell::VACUUM);
    }

    sim.tick();
    // As in the same Tick above: 12,500 g to either side.
    assert_eq!(sim.get(centre), cell(gas, 75_000, 300.0));
}

#[test]
fn an_edit_between_stages_wakes_a_settled_chunk_for_the_rest_of_the_tick() {
    let (elements, wall, gas) = wall_and_gas();
    let mut sim = Simulation::new(elements);
    // Gas at x = 5 and 6, a wall Cell at x = 7, and Vacuum beyond it. The box, walls included,
    // lies inside the Chunk at the origin, whose Cells run from 0 to 31.
    let dug = CellPos::new(7, 5, 5);
    SealedBox::build(&mut sim, wall, CellPos::new(5, 5, 5), CellPos::new(9, 5, 5));
    for x in 5..=6 {
        sim.set(CellPos::new(x, 5, 5), cell(gas, 1_000, 300.0));
    }
    sim.set(dug, cell(wall, 1_000, 300.0));
    // Evenly spread gas and walls that conduct no heat: nothing changes, so the Chunk settles.
    sim.tick();
    assert_eq!(
        (sim.stats().awake_chunks, sim.stats().settled_chunks),
        (0, 1)
    );

    begin_and_run(&mut sim, 1);
    sim.apply(Edit::Dig { pos: dug });
    finish(&mut sim);

    // The gas Cell beside the dug one has two open faces (gas and the new Vacuum), and so has
    // the dug Cell, so it moves 1000 g × 0.25 / 2 = 125 g into it.
    assert_eq!(sim.get(dug), cell(gas, 125, 300.0));
    assert_eq!(
        (sim.stats().awake_chunks, sim.stats().settled_chunks),
        (1, 0)
    );
}

#[test]
fn an_edit_between_stages_is_listed_as_changed_at_once_and_again_when_the_tick_ends() {
    let (elements, wall, _) = wall_and_gas();
    let mut sim = Simulation::new(elements);
    let pos = CellPos::new(5, 5, 5);
    sim.take_changed_chunks();

    begin_and_run(&mut sim, 1);
    sim.apply(Edit::Place {
        pos,
        cell: cell(wall, 1_000, 300.0),
    });

    assert_eq!(sim.take_changed_chunks(), vec![ChunkPos::of(pos)]);
    finish(&mut sim);
    assert_eq!(sim.take_changed_chunks(), vec![ChunkPos::of(pos)]);
}

#[test]
#[should_panic(expected = "between Ticks")]
fn a_checkpoint_partway_through_a_tick_panics() {
    let (mut sim, _, _) = empty_box();
    begin_and_run(&mut sim, 1);
    sim.checkpoint();
}

#[test]
#[should_panic(expected = "between Ticks")]
fn moving_the_focus_partway_through_a_tick_panics() {
    let (mut sim, _, _) = empty_box();
    begin_and_run(&mut sim, 1);
    sim.focus_on(CellPos::new(200, 0, 0));
}
