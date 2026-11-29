//! The prototype Planet (`docs/plans/26-wrapped-planet.md`): a small, flat surface whose x and z
//! wrap, with a walkway across each seam and landmarks to find your way by. Since
//! `docs/plans/27-wrapped-simulation.md`, it has vertical limits of its own, a floor that no Edit
//! changes and that conducts no heat, and small demonstrations of Water, gas and heat crossing
//! the seams.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use sim::{
    Bounds, CHUNK_SIZE, Cell, CellPos, ChunkPos, ChunkSource, Edit, ElementTable, Phase,
    SimSettings, Simulation,
};
#[path = "support/flat_planet.rs"]
mod flat_planet;
use flat_planet::PrototypePlanet;
use worldgen::MissingElements;

const SHIPPED_ELEMENTS: &str = include_str!("../../../assets/elements.ron");

/// Cells around the Planet along x and z: 16 Chunks of 32.
const AROUND: i32 = 512;

fn shipped_elements() -> ElementTable {
    ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped Elements file is valid")
}

/// The prototype Planet, and the Chunks it has generated so far, to read Cells from.
struct Planet {
    source: PrototypePlanet,
    elements: ElementTable,
    chunks: RefCell<HashMap<ChunkPos, Vec<Cell>>>,
}

impl Planet {
    fn new() -> Self {
        let elements = shipped_elements();
        let source = PrototypePlanet::new(&elements).expect("the shipped Elements are enough");
        Self {
            source,
            elements,
            chunks: RefCell::default(),
        }
    }

    /// The Cell at `pos`, as the source generates the Chunk holding it by its canonical address.
    fn cell(&self, pos: CellPos) -> Cell {
        let pos = PrototypePlanet::BOUNDS.canonical_cell(pos);
        let chunk = ChunkPos::of(pos);
        let origin = chunk.origin();
        let size = CHUNK_SIZE as i32;
        let index = ((pos.y - origin.y) * size + (pos.z - origin.z)) * size + (pos.x - origin.x);
        let mut chunks = self.chunks.borrow_mut();
        let cells = chunks
            .entry(chunk)
            .or_insert_with(|| self.source.generate(chunk));
        cells[index as usize]
    }

    fn name(&self, pos: CellPos) -> &str {
        &self.elements.get(self.cell(pos).element).name
    }

    fn phase(&self, pos: CellPos) -> Phase {
        self.elements.get(self.cell(pos).element).phase
    }
}

#[test]
fn the_planet_is_16_chunks_around_from_a_floor_at_y_minus_32_up_to_128() {
    assert_eq!(
        PrototypePlanet::BOUNDS,
        Bounds::wrapped(16, 16)
            .with_vertical_limits(-32, 128)
            .with_floor()
    );
    assert_eq!(PrototypePlanet::BOUNDS.floor_y(), Some(-32));
}

#[test]
fn the_bottom_layer_is_a_floor_that_conducts_no_heat_and_never_transitions() {
    let planet = Planet::new();
    // Under open ground, under the walkways and both seams, under the pond, and under the
    // demonstrations: everywhere, y = −32 is the floor, and just above it is Granite.
    for (x, z) in [
        (100, 300),
        (9, 0),
        (0, 9),
        (511, 511),
        (20, 0),
        (511, 21),
        (30, 511),
        (511, 492),
    ] {
        assert_eq!(
            planet.name(CellPos::new(x, -32, z)),
            "Bedrock",
            "({x}, {z})"
        );
        assert_eq!(
            planet.name(CellPos::new(x, -31, z)),
            "Granite",
            "({x}, {z})"
        );
    }
    let floor = planet
        .elements
        .get(planet.cell(CellPos::new(0, -32, 0)).element);
    assert_eq!(floor.phase, Phase::Solid);
    assert_eq!(floor.conductivity, 0.0);
    assert_eq!((&floor.low, &floor.high), (&None, &None));
}

#[test]
fn a_walkway_runs_all_the_way_around_along_each_axis_across_its_seam() {
    let planet = Planet::new();
    // The X walkway runs along x at z = 8 to 11, and the Z walkway along z at x = 8 to 11: a
    // stripe of Granite in the ground's top layer, y = −1, with open air above it at y = 0 to 2,
    // where a body walks. Checked all the way around, seams included.
    for along in 0..AROUND {
        for across in 8..=11 {
            for pos in [
                CellPos::new(along, 0, across),
                CellPos::new(across, 0, along),
            ] {
                let below = CellPos::new(pos.x, -1, pos.z);
                assert_eq!(planet.name(below), "Granite", "{below:?}");
                for y in 0..=2 {
                    let open = CellPos::new(pos.x, y, pos.z);
                    assert_eq!(planet.phase(open), Phase::Gas, "{open:?}");
                }
            }
        }
    }
    // Beside each walkway is the Dirt it is set in, on both sides of both seams.
    for pos in [
        CellPos::new(511, -1, 7),
        CellPos::new(0, -1, 12),
        CellPos::new(7, -1, 511),
        CellPos::new(12, -1, 0),
    ] {
        assert_eq!(planet.name(pos), "Dirt", "{pos:?}");
    }
}

#[test]
fn each_landmark_stands_where_it_is_listed_in_its_own_shape_and_element() {
    let planet = Planet::new();
    let names: HashSet<&str> = PrototypePlanet::LANDMARKS
        .iter()
        .map(|landmark| landmark.name)
        .collect();
    assert_eq!(names.len(), PrototypePlanet::LANDMARKS.len());
    for landmark in PrototypePlanet::LANDMARKS {
        assert_eq!(
            PrototypePlanet::BOUNDS.canonical_cell(landmark.pos),
            landmark.pos,
            "{} is listed by its canonical address",
            landmark.name
        );
        assert_ne!(
            planet.phase(landmark.pos),
            Phase::Gas,
            "{} isn't at {:?}",
            landmark.name,
            landmark.pos
        );
    }
    let landmark = |name: &str| {
        PrototypePlanet::LANDMARKS
            .iter()
            .find(|landmark| landmark.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .pos
    };

    // The corner pillar: Igneous Rock 4 Cells square and 16 tall, centred on the corner where
    // both seams meet, so a quarter of it lies in each of the four Chunks there.
    assert_eq!(landmark("Corner pillar"), CellPos::new(0, 0, 0));
    for x in [510, 511, 0, 1] {
        for z in [510, 511, 0, 1] {
            assert_eq!(planet.name(CellPos::new(x, 0, z)), "Igneous Rock");
            assert_eq!(planet.name(CellPos::new(x, 15, z)), "Igneous Rock");
            assert_eq!(planet.phase(CellPos::new(x, 16, z)), Phase::Gas);
        }
    }
    assert_eq!(planet.phase(CellPos::new(2, 0, 0)), Phase::Gas);
    assert_eq!(planet.phase(CellPos::new(509, 0, 0)), Phase::Gas);

    // The X seam gate: a Granite arch over the X walkway, its posts and lintel straddling the
    // seam, so walking the walkway passes under it as it crosses.
    assert_eq!(landmark("X seam gate"), CellPos::new(0, 0, 12));
    for x in [511, 0] {
        for z in [6, 7, 12, 13] {
            for y in 0..=5 {
                assert_eq!(planet.name(CellPos::new(x, y, z)), "Granite", "post");
            }
        }
        for z in 6..=13 {
            assert_eq!(planet.name(CellPos::new(x, 6, z)), "Granite", "lintel");
            assert_eq!(planet.name(CellPos::new(x, 7, z)), "Granite", "lintel");
        }
        for z in 8..=11 {
            assert_eq!(planet.phase(CellPos::new(x, 5, z)), Phase::Gas, "opening");
        }
    }
    assert_eq!(planet.phase(CellPos::new(510, 3, 6)), Phase::Gas);
    assert_eq!(planet.phase(CellPos::new(1, 3, 13)), Phase::Gas);

    // The Z seam pond: Water 8 Cells square and 2 deep, beside the Z walkway, straddling the Z
    // seam, on Dirt.
    assert_eq!(landmark("Z seam pond"), CellPos::new(20, -1, 0));
    for x in 16..=23 {
        for z in [508, 511, 0, 3] {
            assert_eq!(planet.name(CellPos::new(x, -1, z)), "Water");
            assert_eq!(planet.name(CellPos::new(x, -2, z)), "Water");
            assert_eq!(planet.name(CellPos::new(x, -3, z)), "Dirt");
            assert_eq!(planet.phase(CellPos::new(x, 0, z)), Phase::Gas);
        }
    }
    assert_eq!(planet.name(CellPos::new(20, -1, 507)), "Dirt");
    assert_eq!(planet.name(CellPos::new(20, -1, 4)), "Dirt");

    // The halfway obelisk: Igneous Rock 3 Cells square and 32 tall beside the X walkway, half a
    // lap from the X seam.
    assert_eq!(landmark("Halfway obelisk"), CellPos::new(256, 0, 19));
    assert_eq!(planet.name(CellPos::new(255, 0, 18)), "Igneous Rock");
    assert_eq!(planet.name(CellPos::new(257, 31, 20)), "Igneous Rock");
    assert_eq!(planet.phase(CellPos::new(256, 32, 19)), Phase::Gas);

    // The far-side pyramid (`docs/plans/28-seamless-planetary-flight.md`): Granite in 8 steps,
    // 15 Cells square at its foot and 1 at its top, centred half a lap from both seams. Each step
    // is a Cell narrower on every side than the one below it: half a width of 7 − y.
    assert_eq!(landmark("Far-side pyramid"), CellPos::new(256, 0, 256));
    for (x, z) in [(249, 249), (263, 263), (249, 263), (256, 256)] {
        assert_eq!(planet.name(CellPos::new(x, 0, z)), "Granite", "the foot");
    }
    assert_eq!(planet.phase(CellPos::new(248, 0, 256)), Phase::Gas);
    assert_eq!(planet.phase(CellPos::new(256, 0, 264)), Phase::Gas);
    // y = 1: from 250 to 262.
    assert_eq!(planet.name(CellPos::new(250, 1, 262)), "Granite");
    assert_eq!(planet.phase(CellPos::new(249, 1, 256)), Phase::Gas);
    // The top, at y = 7, is a single Cell.
    assert_eq!(planet.name(CellPos::new(256, 7, 256)), "Granite");
    assert_eq!(planet.phase(CellPos::new(257, 7, 256)), Phase::Gas);
    assert_eq!(planet.phase(CellPos::new(256, 8, 256)), Phase::Gas);
    // It stands on the Dirt.
    assert_eq!(planet.name(CellPos::new(256, -1, 256)), "Dirt");
}

#[test]
fn the_player_starts_on_the_walkway_crossing_near_the_corner() {
    let planet = Planet::new();
    let spawn = PrototypePlanet::SPAWN;
    // On the crossing of the two walkways, 10 Cells from each seam.
    assert_eq!(spawn, CellPos::new(10, 0, 10));
    assert_eq!(
        planet.name(CellPos::new(spawn.x, spawn.y - 1, spawn.z)),
        "Granite"
    );
    for y in spawn.y..spawn.y + 3 {
        assert_eq!(planet.phase(CellPos::new(spawn.x, y, spawn.z)), Phase::Gas);
    }
}

#[test]
fn a_chunk_is_the_same_whichever_of_its_addresses_it_is_asked_for() {
    let planet = Planet::new();
    let source = &planet.source;
    for (canonical, other) in [
        (ChunkPos::new(0, 0, 0), ChunkPos::new(16, 0, -16)),
        (ChunkPos::new(15, -1, 0), ChunkPos::new(-1, -1, 32)),
        (ChunkPos::new(8, 0, 0), ChunkPos::new(-8, 0, 0)),
    ] {
        assert!(
            source.generate(canonical) == source.generate(other),
            "{canonical:?} and {other:?} differ"
        );
    }
    // And the same each time, from a generator of its own.
    let again = PrototypePlanet::new(&planet.elements).expect("the shipped Elements are enough");
    let chunk = ChunkPos::new(15, -1, 15);
    assert!(source.generate(chunk) == again.generate(chunk));
}

#[test]
fn every_cell_is_full_and_past_none_of_its_phase_transitions() {
    let planet = Planet::new();
    let bottom = PrototypePlanet::BOUNDS.bottom_y() / CHUNK_SIZE as i32;
    // The Chunks around the corner, which hold every landmark there and every demonstration, the
    // bottom layer, and the top one.
    let chunks = [
        ChunkPos::new(0, 0, 0),
        ChunkPos::new(15, -1, 15),
        ChunkPos::new(0, -1, 15),
        ChunkPos::new(15, -1, 0),
        ChunkPos::new(15, 0, 15),
        ChunkPos::new(0, 0, 15),
        ChunkPos::new(8, 0, 0),
        ChunkPos::new(3, bottom, 9),
        ChunkPos::new(7, 3, 2),
    ];
    for chunk in chunks {
        for cell in planet.source.generate(chunk) {
            let element = planet.elements.get(cell.element);
            // Density × 1 m³, in grams, and none in Vacuum: the gas chamber's far half.
            let full = match element.phase {
                Phase::Vacuum => 0,
                _ => ((f64::from(element.density) * 1_000.0).round() as u32).max(1),
            };
            assert_eq!(cell.mass_grams, full, "{} in {chunk:?}", element.name);
            if let Some(low) = &element.low {
                assert!(cell.temperature_k >= low.temperature_k, "{cell:?}");
            }
            if let Some(high) = &element.high {
                assert!(cell.temperature_k <= high.temperature_k, "{cell:?}");
            }
        }
    }
}

#[test]
fn a_table_without_the_elements_the_planet_is_made_of_names_each_one_it_lacks() {
    let error = PrototypePlanet::new(&ElementTable::new()).err();
    assert_eq!(
        error,
        Some(MissingElements {
            names: vec![
                "Oxygen",
                "Dirt",
                "Granite",
                "Igneous Rock",
                "Water",
                "Carbon Dioxide",
                "Bedrock",
            ],
        })
    );
}

#[test]
fn each_demonstration_starts_on_one_side_of_its_seam() {
    let planet = Planet::new();
    let demonstration = |name: &str| {
        PrototypePlanet::DEMONSTRATIONS
            .iter()
            .find(|demonstration| demonstration.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .pos
    };
    for demonstration in PrototypePlanet::DEMONSTRATIONS {
        assert_eq!(
            PrototypePlanet::BOUNDS.canonical_cell(demonstration.pos),
            demonstration.pos,
            "{} is listed by its canonical address",
            demonstration.name
        );
    }

    // The X seam basin: a pit 12 Cells along x, straddling the X seam, 4 across and 4 deep, set
    // in the ground. Water fills it before the seam, and Oxygen past it, open to the Atmosphere.
    assert_eq!(demonstration("X seam basin"), CellPos::new(511, -4, 21));
    for z in 20..=23 {
        for y in -4..=-1 {
            for x in [506, 511] {
                assert_eq!(
                    planet.name(CellPos::new(x, y, z)),
                    "Water",
                    "({x}, {y}, {z})"
                );
            }
            for x in [0, 5] {
                assert_eq!(
                    planet.name(CellPos::new(x, y, z)),
                    "Oxygen",
                    "({x}, {y}, {z})"
                );
            }
            assert_eq!(planet.phase(CellPos::new(505, y, z)), Phase::Solid);
            assert_eq!(planet.phase(CellPos::new(6, y, z)), Phase::Solid);
        }
        assert_eq!(planet.phase(CellPos::new(511, -5, z)), Phase::Solid);
    }

    // The Z seam gas chamber: a sealed Granite box straddling the Z seam, inside 4 Cells along x,
    // 8 along z and 4 tall, on the ground. Carbon Dioxide fills it before the seam, and nothing
    // past it.
    assert_eq!(
        demonstration("Z seam gas chamber"),
        CellPos::new(30, 1, 511)
    );
    for x in 29..=32 {
        for y in 0..=3 {
            for z in [508, 511] {
                assert_eq!(planet.name(CellPos::new(x, y, z)), "Carbon Dioxide");
            }
            for z in [0, 3] {
                assert_eq!(planet.phase(CellPos::new(x, y, z)), Phase::Vacuum);
            }
        }
    }
    for pos in [
        CellPos::new(28, 1, 0),
        CellPos::new(33, 1, 511),
        CellPos::new(30, 1, 507),
        CellPos::new(30, 1, 4),
        CellPos::new(30, 4, 0),
    ] {
        assert_eq!(planet.name(pos), "Granite", "{pos:?}");
    }
    assert_eq!(planet.phase(CellPos::new(30, -1, 0)), Phase::Solid);

    // The X seam heat slab: Granite 8 Cells along x, straddling the X seam, 4 across and 2 tall,
    // on the ground: hot before the seam, cold past it.
    assert_eq!(demonstration("X seam heat slab"), CellPos::new(511, 0, 492));
    for z in 491..=494 {
        for y in 0..=1 {
            for x in [508, 511] {
                let hot = planet.cell(CellPos::new(x, y, z));
                assert_eq!(planet.name(CellPos::new(x, y, z)), "Granite");
                assert_eq!(hot.temperature_k, 1_200.0);
            }
            for x in [0, 3] {
                let cold = planet.cell(CellPos::new(x, y, z));
                assert_eq!(planet.name(CellPos::new(x, y, z)), "Granite");
                assert_eq!(cold.temperature_k, 275.0);
            }
        }
    }
    assert_eq!(planet.phase(CellPos::new(4, 0, 492)), Phase::Gas);
    assert_eq!(planet.phase(CellPos::new(507, 0, 492)), Phase::Gas);
}

/// The prototype Planet's simulation under the shipped Elements, with heat conduction sped up
/// as the game runs it, focused on `focus`.
fn simulated_planet(focus: CellPos) -> Simulation {
    let elements = shipped_elements();
    let source = PrototypePlanet::new(&elements).expect("the shipped Elements are enough");
    let mut sim = Simulation::with_bounds(elements, Box::new(source), PrototypePlanet::BOUNDS);
    let settings = SimSettings {
        conduction_multiplier: 1_000.0,
        ..SimSettings::default()
    };
    sim.set_settings(settings).expect("valid settings");
    sim.focus_on(focus);
    sim
}

#[test]
fn once_the_clock_runs_each_demonstration_crosses_its_seam() {
    // The Active Region around the spawn, Chunks −2 to 1 along x and z, holds all three.
    let mut sim = simulated_planet(PrototypePlanet::SPAWN);
    let id = |name: &str| sim.elements().id_of(name).expect(name);
    let (water, carbon_dioxide) = (id("Water"), id("Carbon Dioxide"));
    let start = sim.total_mass_grams();

    for _ in 0..40 {
        sim.tick();
        // Mass is conserved below the Planet's ceiling, which the Active Region doesn't reach.
        assert_eq!(sim.total_mass_grams(), start);
    }

    // Water has spilled across the X seam into the far half of the basin, along its bottom.
    assert_eq!(sim.get(CellPos::new(0, -4, 21)).element, water);
    // Carbon Dioxide has spread across the Z seam into the far half of the chamber.
    let far = sim.get(CellPos::new(30, 1, 0));
    assert_eq!(far.element, carbon_dioxide, "{far:?}");
    // And heat has crossed the X seam into the cold half of the slab: its first Cell past the
    // seam has warmed from 275 K.
    let warmed = sim.get(CellPos::new(0, 0, 492));
    assert!(warmed.temperature_k > 276.0, "{warmed:?}");
}

#[test]
fn a_warm_cell_on_the_floor_loses_no_heat_to_it_and_no_edit_changes_the_floor() {
    // Just before the X seam, by local address: canonical x = 511.
    let (x, z) = (-1, 100);
    let mut sim = simulated_planet(CellPos::new(x, -28, z));
    let floor_pos = CellPos::new(x, -32, z);
    let floor = sim.get(floor_pos);
    let granite = sim.elements().id_of("Granite").expect("Granite");
    // A warm Cell on the floor, with Vacuum dug out on its other five sides, so the floor is all
    // it touches.
    let warm_pos = CellPos::new(x, -31, z);
    for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, 1, 0)] {
        assert!(sim.apply(Edit::Dig {
            pos: CellPos::new(x + dx, -31 + dy, z + dz),
        }));
    }
    let warm = Cell {
        element: granite,
        mass_grams: 2_700_000,
        temperature_k: 400.0,
    };
    assert!(sim.apply(Edit::Place {
        pos: warm_pos,
        cell: warm
    }));

    for _ in 0..20 {
        sim.tick();
    }

    // Not a joule crossed: the warm Cell is exactly as warm, and the floor exactly as it was.
    assert_eq!(
        sim.get(warm_pos).temperature_k.to_bits(),
        400.0_f32.to_bits()
    );
    assert_eq!(sim.get(floor_pos), floor);

    // No Edit changes the floor, by its local address or by the canonical one past both seams.
    for pos in [floor_pos, CellPos::new(511, -32, z + 512)] {
        for edit in [
            Edit::Dig { pos },
            Edit::Place { pos, cell: warm },
            Edit::ShiftTemperature { pos, kelvin: 300.0 },
        ] {
            assert!(!sim.apply(edit), "{edit:?}");
            assert_eq!(sim.get(floor_pos), floor, "{edit:?}");
        }
    }
}
