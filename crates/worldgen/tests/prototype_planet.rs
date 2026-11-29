//! The prototype Planet (`docs/plans/26-wrapped-planet.md`): a small, flat surface whose x and z
//! wrap, with a walkway across each seam and landmarks to find your way by.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use sim::{
    Bounds, CHUNK_SIZE, Cell, CellPos, ChunkPos, ChunkSource, ElementTable, Phase, WORLD_BOTTOM_Y,
};
use worldgen::{MissingElements, PrototypePlanet};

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
fn the_planet_is_16_chunks_around_along_x_and_z() {
    assert_eq!(PrototypePlanet::BOUNDS, Bounds::wrapped(16, 16));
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
    let bottom = WORLD_BOTTOM_Y / CHUNK_SIZE as i32;
    let chunks = [
        ChunkPos::new(0, 0, 0),
        ChunkPos::new(15, -1, 15),
        ChunkPos::new(0, -1, 15),
        ChunkPos::new(8, 0, 0),
        ChunkPos::new(3, bottom, 9),
        ChunkPos::new(7, 3, 2),
    ];
    for chunk in chunks {
        for cell in planet.source.generate(chunk) {
            let element = planet.elements.get(cell.element);
            // Density × 1 m³, in grams.
            let full = ((f64::from(element.density) * 1_000.0).round() as u32).max(1);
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
            names: vec!["Oxygen", "Dirt", "Granite", "Igneous Rock", "Water"],
        })
    );
}
