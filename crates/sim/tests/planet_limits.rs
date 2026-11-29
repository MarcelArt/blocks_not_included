//! A Planet's own limits (`docs/plans/27-wrapped-simulation.md`): its vertical limits, which
//! loading and gas escaping to space follow, and the floor on its bottom layer, which no Edit
//! changes by any address. And how large a Planet a Tick copes with across its seams.

mod common;

use std::sync::{Arc, Mutex};

use common::*;
use sim::{
    Bounds, CHUNK_SIZE, Cell, CellPos, ChunkPos, ChunkSource, Edit, Element, ElementId,
    ElementTable, MAX_WRAP_CHUNKS, Simulation, WORLD_BOTTOM_Y, WORLD_TOP_Y,
};

const CHUNK_VOLUME: usize = CHUNK_SIZE * CHUNK_SIZE * CHUNK_SIZE;

/// A Planet like the prototype's: 16 Chunks around along x and z, from y = −32 up to 128, with
/// a floor on its bottom layer, y = −32.
const PLANET: Bounds = Bounds::wrapped(16, 16)
    .with_vertical_limits(-32, 128)
    .with_floor();
const FLOOR_Y: i32 = -32;

/// A source that fills every Chunk with a solid marker, and records which Chunks it generated.
struct MarkerSource {
    marker: ElementId,
    generated: Arc<Mutex<Vec<ChunkPos>>>,
}

impl ChunkSource for MarkerSource {
    fn generate(&self, chunk: ChunkPos) -> Vec<Cell> {
        self.generated.lock().unwrap().push(chunk);
        vec![cell(self.marker, 1_000, 300.0); CHUNK_VOLUME]
    }
}

/// Every Chunk is all Vacuum.
struct VacuumSource;

impl ChunkSource for VacuumSource {
    fn generate(&self, _: ChunkPos) -> Vec<Cell> {
        vec![Cell::VACUUM; CHUNK_VOLUME]
    }
}

/// A solid that conducts no heat and never transitions, like the prototype's floor.
fn test_floor() -> Element {
    Element::new("TestFloor")
        .density(3_000.0)
        .specific_heat(1.0)
}

#[test]
fn bounds_carry_their_vertical_limits_and_whether_their_bottom_layer_is_a_floor() {
    assert_eq!((PLANET.bottom_y(), PLANET.top_y()), (-32, 128));
    assert_eq!(PLANET.floor_y(), Some(FLOOR_Y));
    assert_eq!(PLANET.wrap_chunks(), Some([16, 16]));
    // The sandbox's limits are the defaults, without a floor.
    for bounds in [Bounds::INFINITE, Bounds::wrapped(16, 16)] {
        assert_eq!(
            (bounds.bottom_y(), bounds.top_y()),
            (WORLD_BOTTOM_Y, WORLD_TOP_Y)
        );
        assert_eq!(bounds.floor_y(), None);
    }
}

#[test]
fn a_planet_loads_only_the_chunks_within_its_own_vertical_limits() {
    let mut elements = ElementTable::new();
    let marker = elements.add(Element::new("TestMarker").density(1_000.0));
    let generated = Arc::new(Mutex::new(Vec::new()));
    let source = MarkerSource {
        marker,
        generated: Arc::clone(&generated),
    };
    let mut sim = Simulation::with_bounds(elements, Box::new(source), PLANET);
    // In Chunk layers, the Planet runs from −32 / 32 = −1 up to 128 / 32 = 4, exclusive.
    let (bottom, top) = (-1, 4);

    // Near its floor, the box best centred on y = −30 would be Chunk layers −2 and −1; near its
    // ceiling, the one best centred on y = 120, layers 3 and 4. Each is cut off at the Planet's
    // limit, leaving 4 × 1 × 4 = 16 Chunks.
    for (y, layer) in [(-30, bottom), (120, top - 1)] {
        sim.focus_on(CellPos::new(0, y, 0));
        let region = sim.active_region();
        assert_eq!((region.min().y, region.max().y), (layer, layer), "y = {y}");
        assert_eq!(sim.stats().active_chunks, 16, "y = {y}");
    }
    // Far below or above it, the Active Region holds nothing.
    for y in [-200, 1_000] {
        sim.focus_on(CellPos::new(0, y, 0));
        assert!(sim.active_region().is_empty(), "y = {y}");
    }
    // Nothing outside its limits loads, by any address, or takes an Edit.
    let outside = [
        ChunkPos::new(0, bottom - 1, 0),
        ChunkPos::new(16, top, -16),
        // Inside the sandbox's limits, but not this Planet's.
        ChunkPos::new(3, -10, 3),
        ChunkPos::new(3, 6, 3),
    ];
    for chunk in outside {
        sim.load(chunk);
        sim.set(chunk.origin(), cell(marker, 1_000, 300.0));
        assert_eq!(sim.chunk_cells(chunk), None, "{chunk:?} was loaded");
        assert_eq!(sim.get(chunk.origin()), Cell::VACUUM, "{chunk:?}");
    }
    sim.load(ChunkPos::new(3, top - 1, 3));
    assert!(sim.chunk_cells(ChunkPos::new(3, top - 1, 3)).is_some());

    let generated = generated.lock().unwrap().clone();
    assert!(
        generated
            .iter()
            .all(|chunk| (bottom..top).contains(&chunk.y)),
        "the source was asked for a Chunk outside the Planet: {generated:?}"
    );
}

#[test]
fn gas_escapes_through_a_planets_own_ceiling_and_is_counted_as_lost() {
    // The same box of gas, just under y = 64, on a Planet whose ceiling is there and on one whose
    // ceiling is the sandbox's, y = 256.
    let low_ceiling = Bounds::wrapped(16, 16).with_vertical_limits(-32, 64);
    for (bounds, escapes) in [(low_ceiling, true), (Bounds::wrapped(16, 16), false)] {
        let mut elements = ElementTable::new();
        let wall = elements.add(test_wall());
        let gas = elements.add(test_gas("TestGas", 1.0));
        let mut sim = Simulation::with_bounds(elements, Box::new(VacuumSource), bounds);
        // The Active Region best centred on y = 48 holds Chunk layer 1, y = 32 to 63.
        sim.focus_on(CellPos::new(0, 48, 0));
        // Walled in on every side. Under the low ceiling, its walls at y = 64 lie outside the
        // Planet, so `set` ignores them, and the box's top layer is the Planet's.
        let sealed = SealedBox::build(
            &mut sim,
            wall,
            CellPos::new(0, 62, 0),
            CellPos::new(3, 63, 3),
        );
        for pos in sealed.inside() {
            sim.set(pos, cell(gas, 10_000, 300.0));
        }
        let start = sim.total_mass_grams();

        for _ in 0..10 {
            sim.tick();
            let stats = sim.stats();
            // Mass is conserved below the ceiling: what left was lost to space, and counted.
            assert_eq!(
                stats.total_mass_grams + stats.mass_lost_to_space_grams,
                start,
                "{bounds:?}"
            );
        }

        let lost = sim.stats().mass_lost_to_space_grams;
        if escapes {
            // Each of the top layer's 16 Cells loses 1% of 10,000 g on the first Tick alone.
            assert!(lost >= 16 * 100, "{lost} g lost");
        } else {
            assert_eq!(lost, 0);
        }
    }
}

#[test]
fn no_edit_digs_overwrites_or_warms_a_planets_floor_by_any_address() {
    let mut elements = ElementTable::new();
    let floor = elements.add(test_floor());
    let rock = elements.add(test_wall());
    let mut sim = Simulation::with_bounds(elements, Box::new(VacuumSource), PLANET);
    sim.focus_on(CellPos::new(5, FLOOR_Y + 4, 5));
    let floor_cell = cell(floor, 3_000_000, 300.0);
    let canonical = CellPos::new(5, FLOOR_Y, 5);
    sim.set(canonical, floor_cell);
    sim.take_changed_chunks();

    // The Cell by its canonical address, from a lap behind along x, and from past both seams.
    let addresses = [
        canonical,
        CellPos::new(5 - 512, FLOOR_Y, 5),
        CellPos::new(5 + 512, FLOOR_Y, 5 - 512),
    ];
    for pos in addresses {
        let edits = [
            Edit::Dig { pos },
            Edit::Place {
                pos,
                cell: cell(rock, 1_000, 900.0),
            },
            Edit::ShiftTemperature { pos, kelvin: 500.0 },
            Edit::ShiftTemperature {
                pos,
                kelvin: -100.0,
            },
        ];
        for edit in edits {
            assert!(!sim.apply(edit), "{edit:?} was applied");
            assert!(
                sim.get(canonical) == floor_cell
                    && sim.get(canonical).temperature_k.to_bits() == 300.0_f32.to_bits(),
                "{edit:?} changed the floor to {:?}",
                sim.get(canonical)
            );
        }
    }
    // Even a floor Cell that holds nothing yet takes no Edit.
    let bare = CellPos::new(40, FLOOR_Y, 40);
    assert!(!sim.apply(Edit::Place {
        pos: bare,
        cell: cell(rock, 1_000, 300.0),
    }));
    assert_eq!(sim.get(bare), Cell::VACUUM);
    assert_eq!(sim.take_changed_chunks(), []);

    // The layer above the floor takes Edits as usual.
    let above = CellPos::new(5 - 512, FLOOR_Y + 1, 5);
    let placed = cell(rock, 1_000, 300.0);
    assert!(sim.apply(Edit::Place {
        pos: above,
        cell: placed
    }));
    assert_eq!(sim.get(above), placed);
    assert!(sim.apply(Edit::Dig { pos: above }));
    assert_eq!(sim.get(above), Cell::VACUUM);

    // Without a floor, a Planet's bottom layer takes Edits like any other.
    let open_bottom = Bounds::wrapped(16, 16).with_vertical_limits(-32, 128);
    let mut sim = Simulation::with_bounds(ElementTable::new(), Box::new(VacuumSource), open_bottom);
    sim.set(canonical, floor_cell);
    assert!(sim.apply(Edit::Dig { pos: addresses[1] }));
    assert_eq!(sim.get(canonical), Cell::VACUUM);
}

#[test]
fn a_tick_across_the_corner_of_the_largest_planet_looks_only_around_the_active_region() {
    // On the widest Planet the bounds allow, the Active Region around the corner holds Chunks
    // whose canonical addresses lie a whole Planet's width apart. A lookup sized to the box
    // around them would span about 2²⁰ × 2 × 2²⁰ Chunks, far more than memory holds. This only
    // completes if the lookup covers the Active Region alone.
    let largest = Bounds::wrapped(MAX_WRAP_CHUNKS, MAX_WRAP_CHUNKS);
    let mut elements = ElementTable::new();
    let wall = elements.add(test_wall());
    let gas = elements.add(test_gas("TestGas", 1.0));
    let mut sim = Simulation::with_bounds(elements, Box::new(VacuumSource), largest);
    // A box across the corner, with gas in the Cell just before both seams.
    let sealed = SealedBox::build(
        &mut sim,
        wall,
        CellPos::new(-2, 1, -2),
        CellPos::new(1, 1, 1),
    );
    sim.set(CellPos::new(-1, 1, -1), cell(gas, 100_000, 300.0));
    let invariants = Invariants::record(&sim, sealed.all());

    run_ticks(&mut sim, 10, &invariants);

    // The gas reached the Cell just past both seams, diagonally across the corner.
    assert_eq!(sim.get(CellPos::new(0, 1, 0)).element, gas);
}
