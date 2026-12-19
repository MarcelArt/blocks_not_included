use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use sim::{
    Bounds, CHUNK_SIZE, Cell, CellPos, ChunkPos, ChunkSource, Element, ElementId, ElementTable,
    Phase, Simulation, WORLD_BOTTOM_Y, WORLD_TOP_Y,
};
use worldgen::{Biome, Generator};

const SHIPPED_ELEMENTS: &str = include_str!("../../../assets/elements.ron");

/// The world's Chunk layers, from the bottom one to just above the top one.
const BOTTOM_CHUNK_Y: i32 = WORLD_BOTTOM_Y / CHUNK_SIZE as i32;
const TOP_CHUNK_Y: i32 = WORLD_TOP_Y / CHUNK_SIZE as i32;

fn shipped_elements() -> ElementTable {
    ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped Elements file is valid")
}

fn generator(seed: u64) -> Generator {
    Generator::new(seed, &shipped_elements()).expect("the shipped Elements are enough")
}

/// The Mass of each Element over the Active Region.
fn grams_by_element(sim: &Simulation) -> HashMap<ElementId, u64> {
    let mut grams = HashMap::new();
    for chunk in sim.active_region().chunks() {
        for cell in sim.chunk_cells(chunk).unwrap_or_default() {
            *grams.entry(cell.element).or_default() += u64::from(cell.mass_grams);
        }
    }
    grams
}

/// Many Chunks to check every Cell of: every Chunk layer of the world, in a few columns spread
/// around the origin.
fn sample_chunks() -> Vec<ChunkPos> {
    let columns = [(0, 0), (-7, 11), (123, -45)];
    (BOTTOM_CHUNK_Y..TOP_CHUNK_Y)
        .flat_map(|y| columns.map(|(x, z)| ChunkPos::new(x, y, z)))
        .collect()
}

/// A generator with `seed`, and Chunks of its world to check every Cell of: the sandbox's
/// [`sample_chunks`], and every Chunk layer of the first Planet at its corner and astride its X
/// seam, halfway along it.
fn sampled_worlds(seed: u64) -> [(Generator, Vec<ChunkPos>); 2] {
    let planet_chunks = (BOTTOM_CHUNK_Y..TOP_CHUNK_Y)
        .flat_map(|y| [(0, 0), (15, 8)].map(|(x, z)| ChunkPos::new(x, y, z)))
        .collect();
    [
        (generator(seed), sample_chunks()),
        (
            planet_generator(seed, worldgen::FIRST_PLANET_BOUNDS),
            planet_chunks,
        ),
    ]
}

/// Chunks around the surface, where the terrain depends on the seed.
const TERRAIN_CHUNKS: [ChunkPos; 3] = [
    ChunkPos::new(0, -1, 0),
    ChunkPos::new(3, 0, -2),
    ChunkPos::new(-5, -3, 7),
];

/// Feeds every Cell's Element index, Mass and temperature, to the bit, into a 64-bit FNV-1a hash.
fn fingerprint(hash: u64, cells: &[Cell]) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    cells
        .iter()
        .flat_map(|cell| {
            let element = cell.element.index().to_le_bytes();
            let mass = cell.mass_grams.to_le_bytes();
            let temperature = cell.temperature_k.to_bits().to_le_bytes();
            [element.as_slice(), &mass, &temperature].concat()
        })
        .fold(hash, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(PRIME)
        })
}

#[test]
fn the_generated_terrain_is_pinned_to_the_rules_revision() {
    // World saves regenerate untouched terrain from the World Seed (ADR 0005), so if the same
    // seed generated other Cells, saved Worlds would change under their players. If this fails,
    // the generator's output has changed: bump `worldgen::RULES_REVISION`, and pin the new
    // fingerprint with it.
    let generator = generator(2026);
    let floor = ChunkPos::new(0, BOTTOM_CHUNK_Y, 0);
    let sky = ChunkPos::new(0, TOP_CHUNK_Y - 1, 0);
    let offset_basis = 0xcbf2_9ce4_8422_2325;
    let hash = TERRAIN_CHUNKS
        .into_iter()
        .chain([floor, sky])
        .fold(offset_basis, |hash, chunk| {
            fingerprint(hash, &generator.generate(chunk))
        });

    assert_eq!((worldgen::RULES_REVISION, hash), (5, 0x9f9c_2742_4471_57d2));
}

#[test]
fn the_saved_planets_terrain_is_pinned_to_the_rules_revision() {
    let bounds = worldgen::FIRST_PLANET_BOUNDS;
    let generator = planet_generator(2026, bounds);
    // Around the surface astride the corner, then the Chunks of `planet_chunks`, the floor and
    // the sky.
    let floor = ChunkPos::new(0, BOTTOM_CHUNK_Y, 0);
    let sky = ChunkPos::new(15, TOP_CHUNK_Y - 1, 15);
    let offset_basis = 0xcbf2_9ce4_8422_2325;
    let hash = [ChunkPos::new(15, -1, 15), ChunkPos::new(0, 0, 0)]
        .into_iter()
        .chain(planet_chunks(bounds))
        .chain([floor, sky])
        .fold(offset_basis, |hash, chunk| {
            fingerprint(hash, &generator.generate(chunk))
        });

    assert_eq!((worldgen::RULES_REVISION, hash), (5, 0xc4d1_217b_2891_bd37));
}

#[test]
fn the_same_seed_and_chunk_give_identical_cells_and_another_seed_gives_different_ones() {
    for chunk in TERRAIN_CHUNKS {
        let first = generator(1).generate(chunk);
        let again = generator(1).generate(chunk);
        let other_seed = generator(2).generate(chunk);

        // Compared without `assert_eq!`, which would print all 32,768 Cells.
        assert!(first == again, "seed 1 gave different Cells for {chunk:?}");
        assert!(
            first != other_seed,
            "seeds 1 and 2 gave the same Cells for {chunk:?}"
        );
    }
}

#[test]
fn generating_chunks_in_a_different_order_gives_identical_cells() {
    // A 3 × 3 × 3 block of Chunks around the surface, plus one far away.
    let mut chunks: Vec<ChunkPos> = (-1..=1)
        .flat_map(|x| (-2..=0).flat_map(move |y| (-1..=1).map(move |z| ChunkPos::new(x, y, z))))
        .collect();
    chunks.push(ChunkPos::new(40, -20, -13));

    let forwards = generator(7);
    let in_order: HashMap<ChunkPos, Vec<Cell>> = chunks
        .iter()
        .map(|&chunk| (chunk, forwards.generate(chunk)))
        .collect();
    let backwards = generator(7);
    let reversed: HashMap<ChunkPos, Vec<Cell>> = chunks
        .iter()
        .rev()
        .map(|&chunk| (chunk, backwards.generate(chunk)))
        .collect();

    for chunk in &chunks {
        assert!(
            in_order[chunk] == reversed[chunk],
            "{chunk:?} came out differently when generated in reverse order"
        );
    }
    // The same generator again, after all the others: still the same Cells.
    assert!(forwards.generate(chunks[0]) == in_order[&chunks[0]]);
}

#[test]
fn a_chunk_well_above_the_surface_is_all_oxygen_at_atmosphere_mass_and_temperature() {
    let elements = shipped_elements();
    let oxygen = elements.id_of("Oxygen").unwrap();
    // The surface stays within 40 Cells of y = 0, so these Chunks, from y = 96 up to the top
    // layer at y = 255, are all sky: in the sandbox, and on the first Planet, astride its corner
    // and its seams.
    let skies = [
        (
            generator(3),
            [(0, 3, 0), (-9, 5, 4), (2, 7, -6)].map(|(x, y, z)| ChunkPos::new(x, y, z)),
        ),
        (
            planet_generator(3, worldgen::FIRST_PLANET_BOUNDS),
            [(0, 3, 0), (15, 5, 4), (2, 7, 15)].map(|(x, y, z)| ChunkPos::new(x, y, z)),
        ),
    ];
    for (generator, chunk) in skies
        .iter()
        .flat_map(|(generator, chunks)| chunks.map(|chunk| (generator, chunk)))
    {
        let cells = generator.generate(chunk);
        for (i, cell) in cells.iter().enumerate() {
            assert_eq!(cell.element, oxygen, "{chunk:?} holds {cell:?}");
            // Oxygen's Density is 1.43 kg/m³, so a 1 m³ Cell holds 1.43 kg = 1,430 g.
            assert_eq!(cell.mass_grams, 1_430, "{chunk:?} holds {cell:?}");
            // The Atmosphere is generated at its Biome's temperature, from 253 K over the Tundra
            // to 318 K over the Desert, the same all the way up a column. Cells are listed a layer
            // at a time, so the Cell `i` modulo a layer's 1,024 Cells is the same column's, at the
            // bottom of the Chunk.
            let below = cells[i % (CHUNK_SIZE * CHUNK_SIZE)];
            assert_eq!(cell.temperature_k, below.temperature_k, "{chunk:?}");
            assert!(
                (253.0..=318.0).contains(&cell.temperature_k),
                "{chunk:?} holds {cell:?}"
            );
            // Over spawn, always Temperate, it is 293 K; the tolerance only allows for rounding.
            if (chunk.x, chunk.z) == (0, 0) {
                assert!(
                    (cell.temperature_k - 293.0).abs() < 0.01,
                    "{chunk:?} holds {cell:?}"
                );
            }
        }
    }
}

#[test]
fn going_down_the_average_temperature_of_solid_cells_rises_with_every_chunk_layer() {
    let elements = shipped_elements();
    let generator = generator(4);
    let is_solid = |cell: &Cell| elements.get(cell.element).phase == Phase::Solid;

    // A 2 × 2 column of Chunks, from the top of the world to the bottom.
    let mut layers = Vec::new();
    for y in (BOTTOM_CHUNK_Y..TOP_CHUNK_Y).rev() {
        let (mut sum_k, mut count) = (0.0_f64, 0_u32);
        for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            // Magma is a liquid, so the band at 1600 K never counts.
            for cell in generator.generate(ChunkPos::new(x, y, z)) {
                if is_solid(&cell) {
                    sum_k += f64::from(cell.temperature_k);
                    count += 1;
                }
            }
        }
        // Layers of sky hold no solid Cells.
        if count > 0 {
            layers.push((y, sum_k / f64::from(count)));
        }
    }

    // The ground spans 128 Cells below y = 0, which is 4 layers, plus whatever the hills above
    // y = 0 add. The bottom layer, holding the Perlite shell and Granite over the Magma band,
    // must still be warmer than the one above it.
    assert!(
        layers.len() >= 4,
        "only {} layers hold solids",
        layers.len()
    );
    for pair in layers.windows(2) {
        let [(upper_y, upper_k), (lower_y, lower_k)] = pair else {
            unreachable!()
        };
        assert!(
            lower_k > upper_k,
            "solids average {lower_k} K in layer {lower_y}, but {upper_k} K in layer {upper_y} above it"
        );
    }
}

#[test]
fn the_bottom_of_the_sandbox_is_magma_under_a_perlite_shell_with_gaps() {
    let elements = shipped_elements();
    let magma = elements.id_of("Magma").unwrap();
    let perlite = elements.id_of("Perlite").unwrap();
    let generator = generator(5);
    let size = CHUNK_SIZE as i32;
    let (mut covered, mut open) = (0_u32, 0_u32);
    for (x, z) in [(0, 0), (-1, 3), (17, -40), (-200, -9)] {
        let chunk = ChunkPos::new(x, BOTTOM_CHUNK_Y, z);
        let origin = chunk.origin();
        assert_eq!(origin.y, -128);
        let cells = generator.generate(chunk);
        // Cells are listed a layer at a time, x fastest, then z.
        let at =
            |dx: i32, y: i32, dz: i32| cells[(((y - origin.y) * size + dz) * size + dx) as usize];
        for (dx, dz) in (0..size).flat_map(|dx| (0..size).map(move |dz| (dx, dz))) {
            // Without a floor, the band fills the bottom 8 layers, −128 to −121.
            for y in -128..=-121 {
                assert_eq!(at(dx, y, dz).element, magma, "{chunk:?}, ({dx}, {y}, {dz})");
            }
            // The shell, −120 to −118, is whole or, in a gap, not there at all.
            let perlite_cells = (-120..=-118)
                .filter(|&y| at(dx, y, dz).element == perlite)
                .count();
            match perlite_cells {
                3 => covered += 1,
                0 => open += 1,
                _ => panic!("{chunk:?}, ({dx}, {dz}): {perlite_cells} of the shell's 3 Cells"),
            }
        }
    }
    // Most of the shell is whole, and somewhere among these 4096 columns it has a gap.
    assert!(open > 0, "no gaps in {covered} columns");
    assert!(covered > 4 * open, "{open} columns open, {covered} covered");
}

#[test]
fn every_generated_cell_lies_within_its_elements_phase_transition_range() {
    let elements = shipped_elements();
    for (generator, chunks) in sampled_worlds(6) {
        for chunk in chunks {
            for cell in generator.generate(chunk) {
                let element = elements.get(cell.element);
                if let Some(low) = &element.low {
                    assert!(
                        cell.temperature_k >= low.temperature_k,
                        "{chunk:?} holds {} at {} K, below its low threshold of {} K",
                        element.name,
                        cell.temperature_k,
                        low.temperature_k
                    );
                }
                if let Some(high) = &element.high {
                    assert!(
                        cell.temperature_k <= high.temperature_k,
                        "{chunk:?} holds {} at {} K, above its high threshold of {} K",
                        element.name,
                        cell.temperature_k,
                        high.temperature_k
                    );
                }
            }
        }
    }
}

#[test]
fn generated_cells_keep_the_invariants() {
    let elements = shipped_elements();
    for (generator, chunks) in sampled_worlds(7) {
        for chunk in chunks {
            for cell in generator.generate(chunk) {
                let element = elements.get(cell.element);
                match element.phase {
                    Phase::Vacuum => assert_eq!(cell.mass_grams, 0, "{chunk:?}: {cell:?}"),
                    _ => assert!(cell.mass_grams >= 1, "{chunk:?}: {cell:?} holds no Mass"),
                }
                if element.phase == Phase::Liquid {
                    // A liquid's Capacity is its Density × 1 m³: kg/m³ × 1000 g/kg, so 1,000,000 g
                    // for Water at 1000 kg/m³ and 2,600,000 g for Magma at 2600 kg/m³.
                    let capacity_grams = (f64::from(element.density) * 1_000.0).round() as u32;
                    assert!(
                        cell.mass_grams <= capacity_grams,
                        "{chunk:?}: {cell:?} holds more than {}'s Capacity of {capacity_grams} g",
                        element.name
                    );
                }
            }
        }
    }
}

#[test]
fn the_first_tick_of_a_freshly_generated_fully_active_region_makes_no_phase_transition() {
    let elements = shipped_elements();
    // Near the surface; around the depth where Water pockets give way to Steam (about 43 Cells
    // down); among the Gold and Iron Ore; and on the floor, where Granite gives way to the
    // Perlite shell over the Magma band.
    let planet = worldgen::FIRST_PLANET_BOUNDS;
    let sandbox = |focus| (focus, None, 8);
    // And on the first Planet: astride its corner, near the surface, and on its floor, astride the
    // X seam, where the Magma band lies on Bedrock.
    let on_planet = |focus| (focus, Some(planet), 8);
    // And on the surface well inside a Desert and a Tundra (step 61), where the ground starts at
    // 313 K and 258 K, and Water pockets come out as Steam and Ice nearer the surface.
    let biomes = Planet::new(13, planet);
    let map = BiomeMap::of(&biomes.generator);
    let inside = |biome| {
        let (x, z) = map.cores(biome, 8)[0];
        (CellPos::new(x, biomes.surface_y(x, z), z), Some(planet), 13)
    };
    for (focus, bounds, seed) in [
        sandbox(CellPos::new(0, 0, 0)),
        sandbox(CellPos::new(40, -64, -25)),
        sandbox(CellPos::new(0, -100, 0)),
        sandbox(CellPos::new(-30, WORLD_BOTTOM_Y + 24, 10)),
        on_planet(CellPos::new(0, 0, 0)),
        on_planet(CellPos::new(511, WORLD_BOTTOM_Y + 24, 200)),
        inside(Biome::Desert),
        inside(Biome::Tundra),
    ] {
        let mut sim = match bounds {
            None => Simulation::with_source(elements.clone(), Box::new(generator(seed))),
            Some(bounds) => Simulation::with_bounds(
                elements.clone(),
                Box::new(planet_generator(seed, bounds)),
                bounds,
            ),
        };
        sim.focus_on(focus);
        let stats = sim.stats();
        // The default Active Region is 4 × 2 × 4 Chunks, all freshly generated and awake.
        assert_eq!(stats.active_chunks, 32, "around {focus:?}");
        assert_eq!(stats.awake_chunks, 32, "around {focus:?}");
        let before = grams_by_element(&sim);

        sim.tick();

        // Flows move Mass between Cells but keep each Element's total; only a Phase Transition
        // turns one Element's Mass into another's.
        assert_eq!(
            grams_by_element(&sim),
            before,
            "around {focus:?}, the first Tick changed some Element's total Mass"
        );
    }
}

// Added during implementation, at the same seam.

#[test]
fn underground_there_are_oxygen_caves_and_pockets_of_water_steam_carbon_dioxide_and_hydrogen() {
    let elements = shipped_elements();
    let generator = generator(9);
    let mut grams_by_element: HashMap<&str, u64> = HashMap::new();
    // All four underground Chunk layers, from y = −128 up to −1.
    for y in BOTTOM_CHUNK_Y..0 {
        for (x, z) in [(0, 0), (5, -3), (-11, 8), (40, 17), (-63, -50), (90, 2)] {
            for cell in generator.generate(ChunkPos::new(x, y, z)) {
                *grams_by_element
                    .entry(&elements.get(cell.element).name)
                    .or_default() += u64::from(cell.mass_grams);
            }
        }
    }
    // Water deeper than about 43 Cells, (373.15 − 288) / 2, is past its boiling point, so it
    // comes out as Steam; shallower Water stays Water.
    for name in ["Oxygen", "Water", "Steam", "Carbon Dioxide", "Hydrogen"] {
        assert!(
            grams_by_element.get(name).is_some_and(|&grams| grams > 0),
            "no {name} underground: {grams_by_element:?}"
        );
    }
}

#[test]
fn a_generator_names_every_element_the_layout_needs_that_the_table_lacks() {
    let mut elements = ElementTable::new();
    for name in ["Oxygen", "Dirt", "Granite", "Water"] {
        elements.add(Element::new(name).density(1_000.0).specific_heat(1.0));
    }

    let Err(missing) = Generator::new(1, &elements) else {
        panic!(
            "built a generator without Magma, Perlite, Carbon Dioxide, Hydrogen, ores or the \
             Biomes' Grass, Sand, Sandstone and Ice"
        );
    };

    let mut names = missing.names.clone();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "Carbon Dioxide",
            "Coal Ore",
            "Copper Ore",
            "Gold Ore",
            "Grass",
            "Hydrogen",
            "Ice",
            "Iron Ore",
            "Magma",
            "Perlite",
            "Sand",
            "Sandstone"
        ]
    );
    let message = missing.to_string();
    for name in names {
        assert!(message.contains(name), "{message:?} doesn't name {name}");
    }
}

// Wrapped Planets (`docs/plans/30-generate-wrapped-terrain.md`).

/// A Planet unlike the first, 4 Chunks around along x (128 Cells) and 6 along z (192 Cells), so a
/// swapped pair of periods shows.
fn uneven_planet() -> Bounds {
    Bounds::wrapped(4, 6)
        .with_vertical_limits(-1024, 256)
        .with_floor()
}

/// A Planet the first one's size, 16 Chunks around, but with its floor 1024 Cells down. Caves and
/// pockets depend on how far around a Planet is, not on how deep it goes, so this one has the
/// first Planet's, with far more ground below y = −64 to count them in than the first Planet's 52
/// layers of Cells above its shell.
fn deep_first_planet() -> Bounds {
    Bounds::wrapped(16, 16)
        .with_vertical_limits(-1024, 256)
        .with_floor()
}

fn planet_generator(seed: u64, bounds: Bounds) -> Generator {
    Generator::with_bounds(seed, &shipped_elements(), bounds)
        .expect("the shipped Elements are enough")
}

/// A Planet's generator, and the Chunks it has generated so far, to read Cells from by any
/// address.
struct Planet {
    generator: Generator,
    bounds: Bounds,
    elements: ElementTable,
    chunks: RefCell<HashMap<ChunkPos, Vec<Cell>>>,
}

impl Planet {
    fn new(seed: u64, bounds: Bounds) -> Self {
        Self {
            generator: planet_generator(seed, bounds),
            bounds,
            elements: shipped_elements(),
            chunks: RefCell::default(),
        }
    }

    /// The Cell at `pos`, from the Chunk holding it, generated by its canonical address.
    fn cell(&self, pos: CellPos) -> Cell {
        let pos = self.bounds.canonical_cell(pos);
        let chunk = ChunkPos::of(pos);
        let origin = chunk.origin();
        let size = CHUNK_SIZE as i32;
        let index = ((pos.y - origin.y) * size + (pos.z - origin.z)) * size + (pos.x - origin.x);
        let mut chunks = self.chunks.borrow_mut();
        let cells = chunks
            .entry(chunk)
            .or_insert_with(|| self.generator.generate(chunk));
        cells[index as usize]
    }

    fn name(&self, pos: CellPos) -> &str {
        &self.elements.get(self.cell(pos).element).name
    }

    /// Whether the Perlite shell covers the column at `x`, `z`, where its 3 Cells would start at
    /// `y`: all three are Perlite, or, in a gap, none is, and none is Magma either.
    fn shell_covers(&self, x: i32, y: i32, z: i32) -> bool {
        let names: Vec<&str> = (y..y + 3)
            .map(|y| self.name(CellPos::new(x, y, z)))
            .collect();
        match names[..] {
            ["Perlite", "Perlite", "Perlite"] => true,
            _ if !names
                .iter()
                .any(|&name| ["Perlite", "Magma"].contains(&name)) =>
            {
                false
            }
            _ => panic!("({x}, {y}..{}, {z}) holds {names:?}", y + 3),
        }
    }

    /// The y of the highest Cell at `x`, `z` that isn't gas: the surface, unless a cave breaks
    /// through it there. The surface stays within 40 Cells of y = 0.
    fn surface_y(&self, x: i32, z: i32) -> i32 {
        (-64..64)
            .rev()
            .find(|&y| {
                let element = self.cell(CellPos::new(x, y, z)).element;
                self.elements.get(element).phase != Phase::Gas
            })
            .expect("the surface lies above y = -64")
    }

    /// How many Cells of a Biome's top layer lie at `x`, `z`: Grass and Dirt, or Sand. The
    /// Tundra's Ice sheet is left out, because Water pockets under the Tundra freeze into Ice too;
    /// so is the Desert's Sandstone, which lies deeper than any Dirt.
    fn top_layer_cells(&self, x: i32, z: i32) -> usize {
        (-64..64)
            .filter(|&y| ["Grass", "Dirt", "Sand"].contains(&self.name(CellPos::new(x, y, z))))
            .count()
    }

    /// The temperature of the Atmosphere over `x`, `z`. The surface stays within 40 Cells of
    /// y = 0, so y = 50 lies at least 10 Cells up into it, and it is as warm all the way up.
    fn air_k(&self, x: i32, z: i32) -> f32 {
        let pos = CellPos::new(x, 50, z);
        assert_eq!(self.name(pos), "Oxygen", "{pos:?}");
        self.cell(pos).temperature_k
    }

    /// Whether no cave lies within `depth` Cells of the surface at `x`, `z`, below it or breaking
    /// through it. A cave's Oxygen is at the ground's temperature, 2 K warmer every Cell down,
    /// and never at the Atmosphere's in a Biome away from its borders: so where a cave breaks
    /// through, the gas just above the highest Cell that isn't gas is warmer or colder than the
    /// Atmosphere higher up.
    fn ground_is_whole(&self, x: i32, z: i32, depth: i32) -> bool {
        let surface_y = self.surface_y(x, z);
        let is_gas = |y| {
            self.elements
                .get(self.cell(CellPos::new(x, y, z)).element)
                .phase
                == Phase::Gas
        };
        self.cell(CellPos::new(x, surface_y + 1, z)).temperature_k == self.air_k(x, z)
            && !(surface_y - depth..=surface_y).any(is_gas)
    }

    /// What fills the Cell at `pos`, which lies below the Dirt.
    fn feature(&self, pos: CellPos) -> Feature<'_> {
        match self.name(pos) {
            // Caves are filled with Oxygen.
            "Oxygen" => Feature::Cave,
            name @ ("Water" | "Steam" | "Carbon Dioxide" | "Hydrogen") => Feature::Pocket(name),
            _ => Feature::Rock,
        }
    }
}

/// What fills a Cell underground.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Feature<'a> {
    Cave,
    /// A pocket, and the Element it holds.
    Pocket(&'a str),
    Rock,
}

/// Two neighbouring columns, by their x and z.
type ColumnPair = ((i32, i32), (i32, i32));

/// At a Planet's seams and its corner, pairs of neighbouring columns: those across the seam, and
/// those approaching it from either side, two columns deep.
struct SeamPairs {
    name: &'static str,
    across: Vec<ColumnPair>,
    beside: Vec<ColumnPair>,
}

fn seam_pairs(bounds: Bounds) -> [SeamPairs; 3] {
    let [around_x, around_z] = bounds
        .wrap_chunks()
        .unwrap()
        .map(|chunks| chunks as i32 * CHUNK_SIZE as i32);
    // x then x + 1 for each `x` given, along every z.
    let along_x = |xs: &[i32]| -> Vec<ColumnPair> {
        (0..around_z)
            .flat_map(|z| xs.iter().map(move |&x| ((x, z), ((x + 1) % around_x, z))))
            .collect()
    };
    let along_z = |zs: &[i32]| -> Vec<ColumnPair> {
        (0..around_x)
            .flat_map(|x| zs.iter().map(move |&z| ((x, z), (x, (z + 1) % around_z))))
            .collect()
    };
    // The 6 × 6 columns around the corner, three each side of both seams, and every pair of them
    // diagonally side by side: across a seam if they lie on either side of one. Diagonal
    // neighbours lie farther apart than the X and Z seams' pairs, and are less alike.
    let xs = [around_x - 3, around_x - 2, around_x - 1, 0, 1, 2];
    let zs = [around_z - 3, around_z - 2, around_z - 1, 0, 1, 2];
    let (mut across, mut beside) = (Vec::new(), Vec::new());
    for i in 0..5 {
        for j in 0..5 {
            for (j0, j1) in [(j, j + 1), (j + 1, j)] {
                // Columns 2 and 3 of the 6 lie either side of a seam.
                let pair = ((xs[i], zs[j0]), (xs[i + 1], zs[j1]));
                if i == 2 || j == 2 {
                    across.push(pair);
                } else {
                    beside.push(pair);
                }
            }
        }
    }
    [
        SeamPairs {
            name: "X seam",
            across: along_x(&[around_x - 1]),
            beside: along_x(&[around_x - 3, around_x - 2, 0, 1]),
        },
        SeamPairs {
            name: "Z seam",
            across: along_z(&[around_z - 1]),
            beside: along_z(&[around_z - 3, around_z - 2, 0, 1]),
        },
        SeamPairs {
            name: "corner",
            across,
            beside,
        },
    ]
}

/// The mean of `values`.
fn mean(values: impl Iterator<Item = f64>) -> f64 {
    let (sum, count) = values.fold((0.0, 0), |(sum, count), value| (sum + value, count + 1));
    assert!(count > 0, "the mean of nothing");
    sum / f64::from(count)
}

/// How alike neighbouring Cells underground are, field by field: the Cells of each pair of
/// columns, side by side at every height in a range.
#[derive(Debug)]
struct Likeness {
    /// Of the pairs where either Cell is a cave, the share where both are.
    caves: f64,
    /// Of the pairs where either Cell is a pocket, the share where both are.
    pockets: f64,
    /// Of the pairs where both Cells are pockets, the share holding the same Element.
    pocket_kinds: f64,
}

impl Likeness {
    fn of(planet: &Planet, columns: &[ColumnPair], ys: std::ops::Range<i32>) -> Self {
        let (mut caves, mut pockets, mut kinds) = ([0_u32; 2], [0_u32; 2], [0_u32; 2]);
        let count = |tally: &mut [u32; 2], alike: bool| {
            tally[0] += 1;
            tally[1] += u32::from(alike);
        };
        for &((x0, z0), (x1, z1)) in columns {
            for y in ys.clone() {
                let a = planet.feature(CellPos::new(x0, y, z0));
                let b = planet.feature(CellPos::new(x1, y, z1));
                if a == Feature::Cave || b == Feature::Cave {
                    count(&mut caves, a == b);
                }
                match (a, b) {
                    (Feature::Pocket(_), Feature::Pocket(_)) => {
                        count(&mut pockets, true);
                        count(&mut kinds, a == b);
                    }
                    (Feature::Pocket(_), _) | (_, Feature::Pocket(_)) => count(&mut pockets, false),
                    _ => {}
                }
            }
        }
        let share = |[pairs, alike]: [u32; 2]| {
            // Enough pairs for the share to mean something.
            assert!(pairs >= 100, "only {pairs} pairs");
            f64::from(alike) / f64::from(pairs)
        };
        Self {
            caves: share(caves),
            pockets: share(pockets),
            pocket_kinds: share(kinds),
        }
    }
}

/// Chunks of a Planet, by their canonical addresses: beside the corner and each seam, half a lap
/// away, and in the first Planet's bottom layer, over its floor. All lie in Chunk layer −2 or
/// below, y = −33 and down, so each holds ground whatever the seed: the surface never lies below
/// y = −40.
fn planet_chunks(bounds: Bounds) -> Vec<ChunkPos> {
    let [around_x, around_z] = bounds.wrap_chunks().unwrap().map(|chunks| chunks as i32);
    let (last_x, last_z) = (around_x - 1, around_z - 1);
    vec![
        ChunkPos::new(0, -2, 0),
        ChunkPos::new(last_x, -2, last_z),
        ChunkPos::new(last_x, -2, 1),
        ChunkPos::new(1, -2, last_z),
        ChunkPos::new(around_x / 2, -3, around_z / 2),
        ChunkPos::new(2, -4, 3),
    ]
}

#[test]
fn the_first_planet_is_16_chunks_around_from_a_floor_at_y_minus_128_up_to_256() {
    assert_eq!(
        worldgen::FIRST_PLANET_BOUNDS,
        Bounds::wrapped(16, 16)
            .with_vertical_limits(-128, 256)
            .with_floor()
    );
    // −128 / 32 = −4 up to 256 / 32 − 1 = 7: 12 Chunk layers.
    assert_eq!(worldgen::FIRST_PLANET_BOUNDS.chunk_layers(), -4..=7);
    // 16 Chunks of 32 Cells: 512 m around along x and z, as the prototype Planet is. The vertical
    // limits are the sandbox's.
    assert_eq!(
        (WORLD_BOTTOM_Y, WORLD_TOP_Y),
        (
            worldgen::FIRST_PLANET_BOUNDS.bottom_y(),
            worldgen::FIRST_PLANET_BOUNDS.top_y()
        )
    );
}

#[test]
fn a_planet_gives_identical_cells_for_a_chunk_by_every_address_and_in_any_order() {
    for bounds in [worldgen::FIRST_PLANET_BOUNDS, uneven_planet()] {
        let [around_x, around_z] = bounds.wrap_chunks().unwrap().map(|chunks| chunks as i32);
        let chunks = planet_chunks(bounds);

        let forwards = planet_generator(11, bounds);
        let in_order: Vec<Vec<Cell>> = chunks.iter().map(|&c| forwards.generate(c)).collect();
        let backwards = planet_generator(11, bounds);
        let mut reversed: Vec<Vec<Cell>> = chunks
            .iter()
            .rev()
            .map(|&c| backwards.generate(c))
            .collect();
        reversed.reverse();

        for (i, &chunk) in chunks.iter().enumerate() {
            assert!(
                in_order[i] == reversed[i],
                "{bounds:?}: {chunk:?} came out differently when generated in reverse order"
            );
            // Whole laps away along x, along z, and along both, forwards and back: the same Chunk.
            for (laps_x, laps_z) in [(1, 0), (0, 1), (-1, -1), (3, -2), (-7, 5)] {
                let alias = ChunkPos::new(
                    chunk.x + laps_x * around_x,
                    chunk.y,
                    chunk.z + laps_z * around_z,
                );
                assert!(
                    forwards.generate(alias) == in_order[i],
                    "{bounds:?}: {alias:?}, another address of {chunk:?}, came out differently"
                );
            }
        }
    }
}

#[test]
fn a_planets_periods_along_x_and_z_are_its_own() {
    // Around the uneven Planet, 4 Chunks along x and 6 along z: a Chunk 4 along z, or 6 along x,
    // is another Chunk, unlike one 4 along x or 6 along z.
    let generator = planet_generator(12, uneven_planet());
    for chunk in planet_chunks(uneven_planet()) {
        let cells = generator.generate(chunk);
        let at = |dx: i32, dz: i32| {
            generator.generate(ChunkPos::new(chunk.x + dx, chunk.y, chunk.z + dz))
        };
        assert!(at(4, 0) == cells, "{chunk:?} 4 along x");
        assert!(at(0, 6) == cells, "{chunk:?} 6 along z");
        assert!(at(0, 4) != cells, "{chunk:?} 4 along z is the same Chunk");
        assert!(at(6, 0) != cells, "{chunk:?} 6 along x is the same Chunk");
    }
}

#[test]
fn another_seed_gives_another_planet() {
    for bounds in [worldgen::FIRST_PLANET_BOUNDS, uneven_planet()] {
        let (first, other) = (planet_generator(1, bounds), planet_generator(2, bounds));
        for chunk in planet_chunks(bounds) {
            assert!(
                first.generate(chunk) != other.generate(chunk),
                "{bounds:?}: seeds 1 and 2 gave the same Cells for {chunk:?}"
            );
        }
    }
}

#[test]
fn a_planets_floor_is_bedrock_under_eight_cells_of_magma_at_1600_k_and_a_perlite_shell() {
    let planet = Planet::new(13, worldgen::FIRST_PLANET_BOUNDS);
    // At the corner, beside each seam, half a lap away, and by addresses a lap or more away.
    for (x, z) in [
        (0, 0),
        (511, 511),
        (511, 0),
        (0, 511),
        (256, 300),
        (-1, 3),
        (700, -20),
    ] {
        let floor = CellPos::new(x, -128, z);
        assert_eq!(planet.name(floor), "Bedrock", "{floor:?}");
        // Bedrock's Density is 3000 kg/m³, so a 1 m³ Cell holds 3,000 kg = 3,000,000 g.
        assert_eq!(planet.cell(floor).mass_grams, 3_000_000, "{floor:?}");
        // Above the floor, 8 Cells of Magma, y = −127 to −120, at 1600 K whatever the depth.
        for y in -127..=-120 {
            let pos = CellPos::new(x, y, z);
            assert_eq!(planet.name(pos), "Magma", "{pos:?}");
            assert_eq!(planet.cell(pos).temperature_k, 1600.0, "{pos:?}");
        }
        // Then 3 Cells of Perlite, y = −119 to −117, unless the column lies in a gap.
        planet.shell_covers(x, -119, z);
        // And the ground over the shell is neither.
        let above = CellPos::new(x, -116, z);
        assert!(
            !["Magma", "Perlite"].contains(&planet.name(above)),
            "{above:?} is {}",
            planet.name(above)
        );
    }
    let bedrock = planet
        .elements
        .get(planet.cell(CellPos::new(0, -128, 0)).element);
    assert_eq!(bedrock.phase, Phase::Solid);
    assert_eq!(bedrock.conductivity, 0.0);
    assert_eq!((&bedrock.low, &bedrock.high), (&None, &None));
}

#[test]
fn the_band_and_the_shell_follow_a_planets_own_bottom() {
    let deep = Bounds::wrapped(3, 5).with_vertical_limits(-256, 128);
    // The band 255 Cells down, under a surface within 40 Cells of y = 0, would be at most
    // 288 + 2 × 295 = 878 K on the gradient: far below Magma's freezing point of 1400 K. At
    // 1600 K, whatever its depth, it comes out as Magma.
    let with_floor = Planet::new(14, deep.with_floor());
    // Without a floor, the band reaches the bottom layer: −256 up to −249, 8 Cells.
    let without_floor = Planet::new(14, deep);
    for (planet, band, shell_bottom_y) in [
        (&with_floor, -255..=-248, -247),
        (&without_floor, -256..=-249, -248),
    ] {
        // Along a row of 96 columns, all the way round the Planet along x.
        let mut covered = 0;
        for x in 0..96 {
            for y in band.clone() {
                let pos = CellPos::new(x, y, 70);
                assert_eq!(planet.name(pos), "Magma", "{pos:?}");
            }
            covered += usize::from(planet.shell_covers(x, shell_bottom_y, 70));
        }
        assert!(
            covered > 72,
            "the shell covers only {covered} of 96 columns"
        );
    }
    for (x, z) in [(0, 0), (95, 159), (40, 70)] {
        let at = |y| CellPos::new(x, y, z);
        assert_eq!(with_floor.name(at(-256)), "Bedrock");
        // The first Planet's floor is ground here.
        assert_ne!(with_floor.name(at(-128)), "Bedrock");
    }
}

#[test]
fn the_shell_has_gaps_a_few_cells_across_where_magma_meets_the_ground_or_a_cave() {
    let elements = shipped_elements();
    let [magma, perlite, oxygen] =
        ["Magma", "Perlite", "Oxygen"].map(|name| elements.id_of(name).unwrap());
    let generator = planet_generator(2026, worldgen::FIRST_PLANET_BOUNDS);
    let size = CHUNK_SIZE as i32;
    const AROUND: i32 = 512;
    // Whether the shell is open, for every column of the Planet, by x then z; and how many
    // Cells of open Magma lie under a cave.
    let mut open = vec![false; (AROUND * AROUND) as usize];
    let mut magma_under_caves = 0;
    for (chunk_x, chunk_z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
        let chunk = ChunkPos::new(chunk_x, BOTTOM_CHUNK_Y, chunk_z);
        let origin = chunk.origin();
        let cells = generator.generate(chunk);
        let at =
            |dx: i32, y: i32, dz: i32| cells[(((y - origin.y) * size + dz) * size + dx) as usize];
        for (dx, dz) in (0..size).flat_map(|dx| (0..size).map(move |dz| (dx, dz))) {
            let (x, z) = (origin.x + dx, origin.z + dz);
            // Under a gap as anywhere, the band is whole, at 1600 K.
            for y in -127..=-120 {
                let cell = at(dx, y, dz);
                assert_eq!(
                    (cell.element, cell.temperature_k),
                    (magma, 1600.0),
                    "({x}, {y}, {z})"
                );
            }
            let perlite_cells = (-119..=-117)
                .filter(|&y| at(dx, y, dz).element == perlite)
                .count();
            assert!(
                perlite_cells == 0 || perlite_cells == 3,
                "({x}, {z}): {perlite_cells} of the shell's 3 Cells are Perlite"
            );
            open[(x * AROUND + z) as usize] = perlite_cells == 0;
            magma_under_caves += u32::from(at(dx, -119, dz).element == oxygen);
        }
    }
    let is_open =
        |x: i32, z: i32| open[(x.rem_euclid(AROUND) * AROUND + z.rem_euclid(AROUND)) as usize];

    // A few in a hundred columns are open: with seed 2026, 0.054 of them, in 136 holes. Most
    // holes span 18 to 210 columns, 5 to 16 Cells across.
    let open_columns = open.iter().filter(|&&open| open).count();
    let share = open_columns as f64 / open.len() as f64;
    assert!(
        (0.03..=0.10).contains(&share),
        "{share} of the shell is open"
    );
    // In holes a few Cells across, not scattered columns: most open columns have open neighbours
    // on all four sides, 0.70 of them with seed 2026.
    let inner = (0..AROUND)
        .flat_map(|x| (0..AROUND).map(move |z| (x, z)))
        .filter(|&(x, z)| is_open(x, z))
        .filter(|&(x, z)| {
            [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .all(|(dx, dz)| is_open(x + dx, z + dz))
        })
        .count();
    assert!(
        inner * 2 > open_columns,
        "only {inner} of {open_columns} open columns lie inside a hole"
    );
    // Here and there a cave runs over a gap, and Magma lies open on its floor: under 2017 Cells
    // of cave with seed 2026.
    assert!(magma_under_caves > 0, "no Magma lies open under a cave");

    // Holes carry on across each seam as they do beside it: of the pairs of neighbouring columns
    // where either is open, the share where both are.
    let both_open = |pairs: &[ColumnPair]| {
        let either = pairs
            .iter()
            .filter(|&&((x0, z0), (x1, z1))| is_open(x0, z0) || is_open(x1, z1));
        let (either, both) = either.fold((0, 0), |(either, both), &((x0, z0), (x1, z1))| {
            (
                either + 1,
                both + u32::from(is_open(x0, z0) && is_open(x1, z1)),
            )
        });
        assert!(either >= 20, "only {either} pairs with a gap");
        f64::from(both) / f64::from(either)
    };
    // Along both seams: x then x + 1 along every z, and z then z + 1 along every x.
    let pairs = |xs: &[i32]| -> Vec<ColumnPair> {
        (0..AROUND)
            .flat_map(|i| {
                xs.iter()
                    .flat_map(move |&x| [((x, i), (x + 1, i)), ((i, x), (i, x + 1))])
            })
            .collect()
    };
    let across = both_open(&pairs(&[AROUND - 1]));
    let beside = both_open(&pairs(&[AROUND - 3, 1]));
    // 0.88 across and 0.72 beside, with seed 2026. Unrelated columns would both be open only as
    // often as the shell is, about 0.05.
    assert!(
        across >= 0.7 * beside,
        "gaps alike {across} across the seams, {beside} beside"
    );
}

#[test]
fn only_a_planet_with_a_floor_needs_bedrock() {
    let mut elements = ElementTable::new();
    for name in [
        "Oxygen",
        "Dirt",
        "Granite",
        "Magma",
        "Perlite",
        "Water",
        "Carbon Dioxide",
        "Hydrogen",
        "Coal Ore",
        "Copper Ore",
        "Iron Ore",
        "Gold Ore",
        "Grass",
        "Sand",
        "Sandstone",
        "Ice",
    ] {
        elements.add(Element::new(name).density(1_000.0).specific_heat(1.0));
    }

    let Err(missing) = Generator::with_bounds(1, &elements, worldgen::FIRST_PLANET_BOUNDS) else {
        panic!("built a generator for a Planet with a floor, without Bedrock");
    };
    assert_eq!(missing.names, ["Bedrock"]);
    assert!(Generator::new(1, &elements).is_ok());
    assert!(Generator::with_bounds(1, &elements, Bounds::wrapped(16, 16)).is_ok());
}

#[test]
fn the_surface_and_the_dirt_continue_across_each_seam_and_the_corner() {
    for bounds in [worldgen::FIRST_PLANET_BOUNDS, uneven_planet()] {
        let planet = Planet::new(2026, bounds);
        for seam in seam_pairs(bounds) {
            // The top layer is compared only between columns of one Biome: where two meet, it
            // changes from one Biome's to the other's (step 61).
            let step = |&((x0, z0), (x1, z1)): &ColumnPair| {
                let surface = (planet.surface_y(x0, z0) - planet.surface_y(x1, z1)).abs();
                let dirt =
                    (planet.generator.biome(x0, z0) == planet.generator.biome(x1, z1)).then(|| {
                        planet
                            .top_layer_cells(x0, z0)
                            .abs_diff(planet.top_layer_cells(x1, z1))
                    });
                (surface, dirt)
            };
            let across: Vec<(i32, Option<usize>)> = seam.across.iter().map(step).collect();
            let beside: Vec<(i32, Option<usize>)> = seam.beside.iter().map(step).collect();
            let where_ = format!("{bounds:?}, {}", seam.name);

            // Hills a few hundred Cells across and 40 high climb a Cell every few Cells, so a
            // step between neighbours is 0 or 1 Cells, and now and then 2.
            let highest = across.iter().map(|&(surface, _)| surface).max().unwrap();
            assert!(highest <= 2, "{where_}: a step of {highest} Cells");
            let thickest = across.iter().filter_map(|&(_, dirt)| dirt).max().unwrap();
            assert!(
                thickest <= 1,
                "{where_}: the Dirt thickens by {thickest} Cells"
            );
            if seam.name == "corner" {
                // Too few pairs to compare on average.
                continue;
            }
            // On average, steps across the seam are no larger than those beside it. Without the
            // wrap, the surface at x = 511 and at x = 0 would be unrelated, and lie 15 Cells
            // apart on average.
            let (surface_across, surface_beside) = (
                mean(across.iter().map(|&(surface, _)| f64::from(surface))),
                mean(beside.iter().map(|&(surface, _)| f64::from(surface))),
            );
            assert!(
                surface_across <= 1.5 * surface_beside,
                "{where_}: steps of {surface_across} Cells across, {surface_beside} beside"
            );
            // The Dirt changes thickness every 10 or 20 Cells.
            let (dirt_across, dirt_beside) = (
                mean(
                    across
                        .iter()
                        .filter_map(|&(_, dirt)| dirt)
                        .map(|dirt| dirt as f64),
                ),
                mean(
                    beside
                        .iter()
                        .filter_map(|&(_, dirt)| dirt)
                        .map(|dirt| dirt as f64),
                ),
            );
            assert!(
                dirt_across <= 2.0 * dirt_beside,
                "{where_}: the Dirt changes by {dirt_across} Cells across, {dirt_beside} beside"
            );
        }
    }
}

#[test]
fn caves_and_pockets_continue_across_each_seam_and_the_corner() {
    for bounds in [deep_first_planet(), uneven_planet()] {
        let planet = Planet::new(2026, bounds);
        for seam in seam_pairs(bounds) {
            // Well below the Dirt, which is never deeper than 45 Cells below y = 0. The corner has
            // fewer columns, so it looks deeper, for enough pairs of pockets.
            let ys = if seam.name == "corner" {
                -640..-64
            } else {
                -128..-64
            };
            let across = Likeness::of(&planet, &seam.across, ys.clone());
            let beside = Likeness::of(&planet, &seam.beside, ys);
            // Caves and pockets carry on across the seam about as often as they carry on from
            // one column to the next beside it: 0.75 to 0.88 for caves, 0.36 to 0.63 for pockets
            // and 0.92 to 0.97 for their kinds, with seed 2026. Without the wrap, the two sides
            // would be unrelated, and alike only as often as caves, pockets or a kind of pocket
            // happen to be: about 0.11, 0.05 and 0.35, far below 0.7 times as alike as beside.
            for (field, across, beside) in [
                ("caves", across.caves, beside.caves),
                ("pockets", across.pockets, beside.pockets),
                ("pocket kinds", across.pocket_kinds, beside.pocket_kinds),
            ] {
                assert!(
                    across >= 0.7 * beside,
                    "{bounds:?}, {}: {field} alike {across} across, {beside} beside",
                    seam.name
                );
            }
        }
    }
}

#[test]
fn hills_caves_and_pockets_fill_a_planet_halfway_round_as_beside_its_seams() {
    // The first Planet's hills, caves and pockets, with ground deep enough to count them in.
    let planet = Planet::new(2026, deep_first_planet());
    // The share of Cells in caves and in pockets, over four columns of Chunks, from y = -65 down
    // to -640: well below the Dirt.
    let shares = |chunk_xz: [(i32, i32); 4]| {
        let (mut caves, mut pockets, mut cells) = (0_u32, 0_u32, 0_u32);
        for (x, z) in chunk_xz {
            for y in -20..=-3 {
                let origin = ChunkPos::new(x, y, z).origin();
                let size = CHUNK_SIZE as i32;
                for pos in (0..size).flat_map(|dy| {
                    (0..size).flat_map(move |dz| {
                        (0..size).map(move |dx| {
                            CellPos::new(origin.x + dx, origin.y + dy, origin.z + dz)
                        })
                    })
                }) {
                    match planet.feature(pos) {
                        Feature::Cave => caves += 1,
                        Feature::Pocket(_) => pockets += 1,
                        Feature::Rock => {}
                    }
                    cells += 1;
                }
            }
        }
        planet.chunks.borrow_mut().clear();
        [caves, pockets].map(|count| f64::from(count) / f64::from(cells))
    };
    // Beside the corner, the fields are nearly as they are in the sandbox. Halfway round along x
    // and z, each is a blend of four samples that count equally.
    let beside = shares([(15, 15), (0, 15), (15, 0), (0, 0)]);
    let halfway = shares([(7, 7), (8, 7), (7, 8), (8, 8)]);
    // With seed 2026, caves fill 0.116 of the ground beside the corner and 0.102 halfway round,
    // and pockets 0.050 and 0.047. Weights that added up to 1, rather than their squares, would
    // leave caves 0.007 of it halfway round, and pockets 0.0003.
    for (field, beside, halfway) in [
        ("caves", beside[0], halfway[0]),
        ("pockets", beside[1], halfway[1]),
    ] {
        assert!(
            (0.75..=1.33).contains(&(halfway / beside)),
            "{field} fill {halfway} of the ground halfway round, but {beside} beside the corner"
        );
    }

    // Hills rise and fall along each seam, and along lines halfway round: the surface along each
    // spans at least 20 of the 80 Cells it may. With seed 2026, it spans 44 along the X seam, 65
    // along the Z seam, and 53 and 57 halfway round.
    for (line, column) in [
        ("the X seam", (|i| (0, i)) as fn(i32) -> (i32, i32)),
        ("the Z seam", |i| (i, 0)),
        ("halfway round along x", |i| (256, i)),
        ("halfway round along z", |i| (i, 256)),
    ] {
        let heights: Vec<i32> = (0..512)
            .map(|i| {
                let (x, z) = column(i);
                planet.surface_y(x, z)
            })
            .collect();
        let span = heights.iter().max().unwrap() - heights.iter().min().unwrap();
        assert!(
            span >= 20,
            "along {line}, the surface spans only {span} Cells"
        );
    }
}

#[test]
fn every_generated_world_has_an_oxygen_atmosphere() {
    assert_eq!(worldgen::ATMOSPHERE_GAS, "Oxygen");
    assert!(shipped_elements().id_of(worldgen::ATMOSPHERE_GAS).is_some());
}

// Ore veins (`docs/plans/60-ore-veins.md`).

/// Each ore, the heights it lies within, and how much of the Granite and ore at those heights it
/// makes up, in percent.
const ORES: [(
    &str,
    std::ops::RangeInclusive<i32>,
    std::ops::RangeInclusive<f64>,
); 4] = [
    ("Coal Ore", -50..=30, 2.0..=12.0),
    ("Copper Ore", -80..=-10, 0.5..=6.0),
    ("Iron Ore", -110..=-30, 0.5..=6.0),
    ("Gold Ore", -116..=-80, 0.1..=3.0),
];

/// Columns of Chunks spread around the origin, to look for ore in: from Chunk layer −4, over the
/// shell, up to layer 0, which holds the highest Coal, at y = 30.
fn ore_chunks() -> impl Iterator<Item = ChunkPos> {
    let columns = [
        (0, 0),
        (5, -3),
        (-11, 8),
        (40, 17),
        (-63, -50),
        (90, 2),
        (-20, 70),
        (33, -88),
    ];
    (BOTTOM_CHUNK_Y..=0).flat_map(move |y| columns.map(|(x, z)| ChunkPos::new(x, y, z)))
}

/// Each of `generator`'s Cells in [`ore_chunks`], with its position.
fn ore_chunk_cells(generator: &Generator) -> impl Iterator<Item = (CellPos, Cell)> + '_ {
    let size = CHUNK_SIZE as i32;
    ore_chunks().flat_map(move |chunk| {
        let origin = chunk.origin();
        // Cells are listed a layer at a time, x fastest, then z.
        generator
            .generate(chunk)
            .into_iter()
            .enumerate()
            .map(move |(i, cell)| {
                let i = i as i32;
                let (dx, dz, dy) = (i % size, i / size % size, i / (size * size));
                (
                    CellPos::new(origin.x + dx, origin.y + dy, origin.z + dz),
                    cell,
                )
            })
    })
}

#[test]
fn each_ore_lies_only_within_its_heights_and_some_of_each_appears() {
    let elements = shipped_elements();
    let granite = elements.id_of("Granite").unwrap();
    let ores = ORES.map(|(name, ..)| elements.id_of(name).unwrap());
    // By y, from −128 up to 31: the Cells of each ore, and of Granite or any ore.
    let at = |y: i32| (y - WORLD_BOTTOM_Y) as usize;
    let heights = at(CHUNK_SIZE as i32);
    let mut by_ore = vec![vec![0_u32; heights]; ORES.len()];
    let mut rock = vec![0_u32; heights];
    for (pos, cell) in ore_chunk_cells(&generator(21)) {
        let ore = ores.iter().position(|&ore| ore == cell.element);
        if let Some(ore) = ore {
            by_ore[ore][at(pos.y)] += 1;
        }
        if ore.is_some() || cell.element == granite {
            rock[at(pos.y)] += 1;
        }
    }

    let mut shares = Vec::new();
    for ((name, ys, percent), cells) in ORES.iter().zip(&by_ore) {
        let (mut ore, mut ore_or_granite) = (0, 0);
        for y in WORLD_BOTTOM_Y..CHUNK_SIZE as i32 {
            if ys.contains(&y) {
                ore += cells[at(y)];
                ore_or_granite += rock[at(y)];
            } else {
                assert_eq!(cells[at(y)], 0, "{name} at y = {y}, outside {ys:?}");
            }
        }
        // 7.34% Coal, 4.60% Copper, 4.75% Iron and 2.92% Gold, of 307,960, 461,840, 558,615 and
        // 252,330 Cells of Granite or ore.
        let share = 100.0 * f64::from(ore) / f64::from(ore_or_granite);
        assert!(
            percent.contains(&share),
            "{name} makes up {share:.2}% of the {ore_or_granite} Cells of Granite or ore within \
             {ys:?}, outside {percent:?}"
        );
        shares.push(share);
    }
    let [_, _, iron, gold] = shares[..] else {
        unreachable!()
    };
    assert!(gold < iron, "Gold makes up {gold}%, Iron only {iron}%");
}

#[test]
fn ore_lies_only_where_granite_would() {
    let planet = Planet::new(21, worldgen::FIRST_PLANET_BOUNDS);
    let mut cells_by_element: HashMap<&str, u32> = HashMap::new();
    let mut columns: HashMap<(i32, i32), (i32, usize)> = HashMap::new();
    for (pos, cell) in ore_chunk_cells(&planet.generator) {
        let name = planet.elements.get(cell.element).name.as_str();
        *cells_by_element.entry(name).or_default() += 1;
        if !name.ends_with(" Ore") {
            continue;
        }
        // Never in the Perlite shell, y = −119 to −117, or the Magma band under it, even where
        // the shell has a gap and Granite lies there.
        assert!(pos.y >= -116, "{name} at {pos:?}");
        // Never in the Dirt layer, or whichever top layer the column's Biome has: below it,
        // however thick it is in this column. Where a cave breaks through the surface and some of
        // the layer, the surface lies lower and the layer is thinner by at least as much; where
        // it carves away all of the layer, the highest Cell that isn't gas lies at or above any
        // ore.
        let (surface_y, dirt_depth) = *columns.entry((pos.x, pos.z)).or_insert_with(|| {
            (
                planet.surface_y(pos.x, pos.z),
                planet.top_layer_cells(pos.x, pos.z),
            )
        });
        assert!(
            pos.y <= surface_y - dirt_depth as i32,
            "{name} at {pos:?}, under {dirt_depth} Cells of Dirt from y = {surface_y}"
        );
    }

    // The band, the shell, caves, the Biomes' surface layers and pockets are all decided before
    // ore, so every Element but Granite fills as many Cells as it does with ore switched off
    // (measured so at step 61, seed 21): ore only takes Granite's place. Since step 61, the
    // Desert's Sandstone takes some of the Granite and pockets the Dirt lay over, and the Biomes'
    // temperatures freeze some Water into Ice and boil some into Steam.
    let granite = cells_by_element.remove("Granite").unwrap_or_default();
    let ore: u32 = ORES
        .iter()
        .filter_map(|(name, ..)| cells_by_element.remove(name))
        .sum();
    assert_eq!(granite + ore, 816_977);
    assert!(ore > 0, "no ore among {granite} Cells of Granite");
    assert_eq!(
        cells_by_element,
        HashMap::from([
            ("Oxygen", 291_020),
            ("Water", 4_222),
            ("Steam", 8_926),
            ("Ice", 5_342),
            ("Carbon Dioxide", 17_776),
            ("Hydrogen", 15_958),
            ("Grass", 3_186),
            ("Dirt", 16_025),
            ("Sand", 7_365),
            ("Sandstone", 26_534),
            ("Perlite", 23_661),
            ("Magma", 65_536),
            ("Bedrock", 8_192),
        ])
    );
}

#[test]
fn ore_veins_continue_across_each_seam_and_the_corner() {
    let bounds = worldgen::FIRST_PLANET_BOUNDS;
    let planet = Planet::new(21, bounds);
    // The ore in the Cell at `pos`, if there is one.
    let ore = |pos| Some(planet.name(pos)).filter(|name| name.ends_with(" Ore"));
    // Of the pairs of Cells side by side, in `columns` at every height ore lies at, where either
    // is ore, the share where both are the same ore.
    let alike = |columns: &[ColumnPair]| {
        let (mut pairs, mut alike) = (0_u32, 0_u32);
        for &((x0, z0), (x1, z1)) in columns {
            for y in -116..=30 {
                let (a, b) = (ore(CellPos::new(x0, y, z0)), ore(CellPos::new(x1, y, z1)));
                if a.is_some() || b.is_some() {
                    pairs += 1;
                    alike += u32::from(a == b);
                }
            }
        }
        // Enough pairs for the share to mean something.
        assert!(pairs >= 100, "only {pairs} pairs");
        f64::from(alike) / f64::from(pairs)
    };
    for seam in seam_pairs(bounds) {
        let (across, beside) = (alike(&seam.across), alike(&seam.beside));
        // Veins carry on across the seam about as often as from one column to the next beside
        // it, within the tolerance the caves and pockets have: 0.48 across and 0.51 beside the X
        // seam, 0.51 and 0.50 by the Z seam, and 0.42 and 0.34 at the corner, over 196 and 388
        // pairs. Without the wrap, the two sides would be unrelated, and the same ore only about
        // as often as some ore is at all, under 0.08.
        assert!(
            across >= 0.7 * beside,
            "{}: ore alike {across} across, {beside} beside",
            seam.name
        );
    }
}

// Biomes (`docs/plans/61-biomes.md`).

/// Every Biome.
const BIOMES: [Biome; 3] = [Biome::Temperate, Biome::Desert, Biome::Tundra];

/// Cells around the first Planet along x and z: 16 Chunks of 32.
const FIRST_PLANET_AROUND: i32 = 512;

/// How far the column at `x`, `z` lies from the spawn column, (0, 0), measured around the first
/// Planet: the shorter way along x and along z.
fn distance_from_spawn(x: i32, z: i32) -> f64 {
    let shorter = |d: i32| {
        let d = d.rem_euclid(FIRST_PLANET_AROUND);
        f64::from(d.min(FIRST_PLANET_AROUND - d))
    };
    shorter(x).hypot(shorter(z))
}

/// The offsets from a column to every column within `radius` Cells of it, itself included.
fn within(radius: i32) -> impl Iterator<Item = (i32, i32)> {
    (-radius..=radius)
        .flat_map(move |dx| (-radius..=radius).map(move |dz| (dx, dz)))
        .filter(move |&(dx, dz)| dx * dx + dz * dz <= radius * radius)
}

/// The Biome of every column of the first Planet, by x then z.
struct BiomeMap(Vec<Biome>);

impl BiomeMap {
    fn of(generator: &Generator) -> Self {
        Self(
            (0..FIRST_PLANET_AROUND)
                .flat_map(|x| (0..FIRST_PLANET_AROUND).map(move |z| generator.biome(x, z)))
                .collect(),
        )
    }

    /// The Biome at `x`, `z`, by any address.
    fn at(&self, x: i32, z: i32) -> Biome {
        let (x, z) = (
            x.rem_euclid(FIRST_PLANET_AROUND),
            z.rem_euclid(FIRST_PLANET_AROUND),
        );
        self.0[(x * FIRST_PLANET_AROUND + z) as usize]
    }

    /// Columns every 16 Cells along x and z that lie well inside `biome`: so does every column
    /// within `radius` Cells of them.
    fn cores(&self, biome: Biome, radius: i32) -> Vec<(i32, i32)> {
        (0..FIRST_PLANET_AROUND)
            .step_by(16)
            .flat_map(|x| (0..FIRST_PLANET_AROUND).step_by(16).map(move |z| (x, z)))
            .filter(|&(x, z)| within(radius).all(|(dx, dz)| self.at(x + dx, z + dz) == biome))
            .collect()
    }
}

/// A dozen or so of the columns of `planet`, the first Planet, that lie well inside `biome`,
/// spread over the Planet, where no cave lies within 25 Cells of the surface: as deep as the
/// Desert's Sand and Sandstone reach, 5 + 20 Cells.
fn whole_biome_cores(
    planet: &Planet,
    map: &BiomeMap,
    biome: Biome,
    radius: i32,
) -> Vec<(i32, i32)> {
    let cores = map.cores(biome, radius);
    let step = cores.len().div_ceil(12).max(1);
    cores
        .into_iter()
        .step_by(step)
        .filter(|&(x, z)| planet.ground_is_whole(x, z, 25))
        .collect()
}

#[test]
fn every_biome_is_named_as_the_glossary_names_it() {
    assert_eq!(BIOMES.map(Biome::name), ["Temperate", "Desert", "Tundra"]);
}

#[test]
fn a_planet_holds_all_three_biomes() {
    for seed in [3, 7, 11] {
        let generator = planet_generator(seed, worldgen::FIRST_PLANET_BOUNDS);
        // Every 8 Cells along x and z: 64 × 64 = 4,096 columns.
        let mut columns: HashMap<Biome, u32> = HashMap::new();
        for x in (0..FIRST_PLANET_AROUND).step_by(8) {
            for z in (0..FIRST_PLANET_AROUND).step_by(8) {
                *columns.entry(generator.biome(x, z)).or_default() += 1;
            }
        }
        for biome in BIOMES {
            let share = f64::from(columns.get(&biome).copied().unwrap_or_default()) / 4_096.0;
            assert!(
                share >= 0.10,
                "seed {seed}: the {} covers only {share} of the Planet: {columns:?}",
                biome.name()
            );
        }
    }
}

#[test]
fn the_spawn_is_always_temperate() {
    for seed in 0..20 {
        let planet = planet_generator(seed, worldgen::FIRST_PLANET_BOUNDS);
        let sandbox = generator(seed);
        // Around the corner, by addresses either side of each seam.
        for (x, z) in [(0, 0), (40, 20), (511, 5), (3, 500), (480, 490)] {
            assert!(distance_from_spawn(x, z) <= 48.0, "({x}, {z})");
            assert_eq!(
                planet.biome(x, z),
                Biome::Temperate,
                "seed {seed}, ({x}, {z})"
            );
        }
        // Every column within 48 Cells, by the addresses a lap back too: x = −1 is x = 511.
        for (x, z) in within(48) {
            assert_eq!(
                planet.biome(x, z),
                Biome::Temperate,
                "seed {seed}, ({x}, {z})"
            );
            assert_eq!(
                planet.biome(x, z),
                planet.biome(x.rem_euclid(512), z.rem_euclid(512)),
                "seed {seed}, ({x}, {z})"
            );
            // In the sandbox, measured from (0, 0) straight.
            assert_eq!(
                sandbox.biome(x, z),
                Biome::Temperate,
                "seed {seed}, ({x}, {z})"
            );
        }
    }
}

#[test]
fn each_biome_has_its_own_surface_layers() {
    let mut checked: HashMap<Biome, u32> = HashMap::new();
    for seed in [3, 7, 11] {
        let planet = Planet::new(seed, worldgen::FIRST_PLANET_BOUNDS);
        let map = BiomeMap::of(&planet.generator);
        for biome in BIOMES {
            for (x, z) in whole_biome_cores(&planet, &map, biome, 8) {
                let surface_y = planet.surface_y(x, z);
                // From the surface down, 26 Cells.
                let names: Vec<&str> = (0..=25)
                    .map(|depth| planet.name(CellPos::new(x, surface_y - depth, z)))
                    .collect();
                // How many Cells of `name` lie in a run from `depth` down.
                let run = |depth: usize, name: &str| {
                    names[depth..].iter().take_while(|&&n| n == name).count()
                };
                let where_ = format!("seed {seed}, {} at ({x}, {z}): {names:?}", biome.name());
                match biome {
                    Biome::Temperate => {
                        // Grass, then Dirt: 3 to 5 Cells of ground in all.
                        assert_eq!(names[0], "Grass", "{where_}");
                        assert!((3..=5).contains(&(1 + run(1, "Dirt"))), "{where_}");
                    }
                    Biome::Desert => {
                        let sand = run(0, "Sand");
                        assert!((3..=5).contains(&sand), "{where_}");
                        assert!((10..=20).contains(&run(sand, "Sandstone")), "{where_}");
                    }
                    Biome::Tundra => {
                        // An Ice sheet, then Dirt: 3 to 5 Cells in all.
                        let ice = run(0, "Ice");
                        assert!((1..=2).contains(&ice), "{where_}");
                        assert!((3..=5).contains(&(ice + run(ice, "Dirt"))), "{where_}");
                    }
                }
                *checked.entry(biome).or_default() += 1;
            }
        }
    }
    for biome in BIOMES {
        let checked = checked.get(&biome).copied().unwrap_or_default();
        assert!(
            checked >= 10,
            "only {checked} columns inside the {}",
            biome.name()
        );
    }
}

/// How far inside its Biome a column must lie, every column within this many Cells in the same
/// Biome, for its temperatures to be the Biome's own rather than blended with a neighbour's.
/// Borders blend over about 32 Cells, and gentle ones further. With seeds 3, 7 and 11, every
/// column this far inside starts at its Biome's own temperatures; 8 Cells inside, as the surface
/// layers are checked, only 1,405 of 2,023 do, and 32 Cells inside, 253 of 256 Temperate ones.
const TEMPERATURE_CORE_CELLS: i32 = 40;

#[test]
fn each_biome_starts_at_its_own_temperatures() {
    let mut checked: HashMap<Biome, u32> = HashMap::new();
    for seed in [3, 7, 11] {
        let planet = Planet::new(seed, worldgen::FIRST_PLANET_BOUNDS);
        let map = BiomeMap::of(&planet.generator);
        for biome in BIOMES {
            // The Atmosphere's temperature, and the ground's at the surface.
            let (air_k, surface_k) = match biome {
                Biome::Temperate => (293.0, 288.0),
                Biome::Desert => (318.0, 313.0),
                Biome::Tundra => (253.0, 258.0),
            };
            for (x, z) in whole_biome_cores(&planet, &map, biome, TEMPERATURE_CORE_CELLS) {
                let surface_y = planet.surface_y(x, z);
                // 10 Cells up in the Atmosphere, at the surface, and 20 Cells down, where the
                // ground is 2 K warmer for every Cell: 40 K. The tolerance only allows for
                // rounding.
                for (depth, expected_k) in [(-10, air_k), (0, surface_k), (20, surface_k + 40.0)] {
                    let pos = CellPos::new(x, surface_y - depth, z);
                    let temperature_k = planet.cell(pos).temperature_k;
                    assert!(
                        (temperature_k - expected_k).abs() < 0.01,
                        "seed {seed}, {} at {pos:?}: {temperature_k} K, not {expected_k} K",
                        biome.name()
                    );
                }
                *checked.entry(biome).or_default() += 1;
            }
        }
    }
    for biome in BIOMES {
        let checked = checked.get(&biome).copied().unwrap_or_default();
        assert!(
            checked >= 10,
            "only {checked} columns inside the {}",
            biome.name()
        );
    }
}

#[test]
fn temperatures_blend_across_biome_borders() {
    let planet = Planet::new(7, worldgen::FIRST_PLANET_BOUNDS);
    let (mut borders, mut steepest_k) = (0_u32, 0.0_f32);
    let (mut coldest_k, mut warmest_k) = (f32::MAX, f32::MIN);
    for at in [0, 100, 250, 400] {
        for column in [(|i, at| (i, at)) as fn(i32, i32) -> (i32, i32), |i, at| {
            (at, i)
        }] {
            // A full lap, back to the column it started from.
            let columns: Vec<(i32, i32)> =
                (0..=FIRST_PLANET_AROUND).map(|i| column(i, at)).collect();
            for pair in columns.windows(2) {
                let &[(x0, z0), (x1, z1)] = pair else {
                    unreachable!()
                };
                let (air_k, next_k) = (planet.air_k(x0, z0), planet.air_k(x1, z1));
                steepest_k = steepest_k.max((air_k - next_k).abs());
                (coldest_k, warmest_k) = (coldest_k.min(air_k), warmest_k.max(air_k));
                borders +=
                    u32::from(planet.generator.biome(x0, z0) != planet.generator.biome(x1, z1));
            }
        }
    }
    // The laps cross Biomes, from the Tundra's 253 K to the Desert's 318 K: with seed 7, 48
    // borders, and neighbouring Atmospheres differ by at most 2.2 K.
    assert!(borders > 0, "the laps cross no border");
    assert!(
        coldest_k < 260.0 && warmest_k > 310.0,
        "the Atmosphere only spans {coldest_k} K to {warmest_k} K"
    );
    // 65 K over about 32 Cells is about 2 K per Cell; the bound allows the noise's steeper spots.
    assert!(
        steepest_k <= 4.0,
        "neighbouring columns' Atmospheres differ by {steepest_k} K"
    );
}

#[test]
fn no_sand_is_generated_over_anything_it_could_fall_into() {
    let bounds = worldgen::FIRST_PLANET_BOUNDS;
    let elements = shipped_elements();
    let sand = elements.id_of("Sand").unwrap();
    let size = CHUNK_SIZE as i32;
    // 20 columns well inside a Desert, each in a Chunk column of its own.
    let mut deserts: Vec<(u64, i32, i32)> = Vec::new();
    for seed in [3, 7, 11] {
        let planet = Planet::new(seed, bounds);
        let mut chunk_columns = HashSet::new();
        let columns: Vec<(i32, i32)> = BiomeMap::of(&planet.generator)
            .cores(Biome::Desert, 8)
            .into_iter()
            .filter(|&(x, z)| chunk_columns.insert((x.div_euclid(size), z.div_euclid(size))))
            .take(20 - deserts.len())
            .collect();
        let mut sand_cells = 0;
        for &(x, z) in &columns {
            // Every Sand Cell in Chunk layers −2 to 1, y = −64 to 63, around the surface.
            for chunk_y in -2..=1 {
                let origin =
                    ChunkPos::new(x.div_euclid(size), chunk_y, z.div_euclid(size)).origin();
                for (dx, dy, dz) in (0..size).flat_map(|dx| {
                    (0..size).flat_map(move |dy| (0..size).map(move |dz| (dx, dy, dz)))
                }) {
                    let pos = CellPos::new(origin.x + dx, origin.y + dy, origin.z + dz);
                    if planet.cell(pos).element != sand {
                        continue;
                    }
                    sand_cells += 1;
                    let below = CellPos::new(pos.x, pos.y - 1, pos.z);
                    let below_element = planet.elements.get(planet.cell(below).element);
                    assert_eq!(
                        below_element.phase,
                        Phase::Solid,
                        "seed {seed}: Sand at {pos:?} over {}",
                        below_element.name
                    );
                }
            }
        }
        assert!(
            columns.is_empty() || sand_cells > 0,
            "seed {seed}: no Sand in its Deserts"
        );
        deserts.extend(columns.into_iter().map(|(x, z)| (seed, x, z)));
    }
    assert_eq!(deserts.len(), 20, "only {} Desert columns", deserts.len());

    // No Sand moves in the first Tick of a fully Active Region on a Desert.
    let (seed, x, z) = deserts[0];
    let surface_y = Planet::new(seed, bounds).surface_y(x, z);
    let mut sim = Simulation::with_bounds(
        elements.clone(),
        Box::new(planet_generator(seed, bounds)),
        bounds,
    );
    sim.focus_on(CellPos::new(x, surface_y, z));
    // The default Active Region is 4 × 2 × 4 Chunks, all freshly generated and awake.
    assert_eq!(sim.stats().awake_chunks, 32);
    let sand_positions = |sim: &Simulation| -> Vec<CellPos> {
        sim.active_region()
            .chunks()
            .flat_map(|chunk| {
                let origin = chunk.origin();
                // Cells are listed a layer at a time, x fastest, then z.
                let cells = sim.chunk_cells(chunk).unwrap_or_default();
                cells
                    .iter()
                    .enumerate()
                    .filter(|(_, cell)| cell.element == sand)
                    .map(move |(i, _)| {
                        let i = i as i32;
                        let (dx, dz, dy) = (i % size, i / size % size, i / (size * size));
                        CellPos::new(origin.x + dx, origin.y + dy, origin.z + dz)
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let before = sand_positions(&sim);
    assert!(!before.is_empty(), "no Sand around {x}, {z}");
    let start_grams = sim.total_mass_grams();

    sim.tick();

    assert_eq!(
        sim.total_mass_grams(),
        start_grams,
        "the Tick changed the total Mass"
    );
    assert!(
        sand_positions(&sim) == before,
        "Sand moved in the first Tick around ({x}, {surface_y}, {z})"
    );
}

#[test]
fn biomes_and_temperatures_continue_across_each_seam_and_the_corner() {
    let bounds = worldgen::FIRST_PLANET_BOUNDS;
    let planet = Planet::new(2026, bounds);
    // With seed 2026, all three Biomes meet each seam, but the corner lies in the spawn's
    // Temperate.
    for seam in seam_pairs(bounds) {
        let where_ = format!("{bounds:?}, {}", seam.name);
        // Of the pairs of neighbouring columns, the share in the same Biome.
        let alike = |pairs: &[ColumnPair]| {
            let same = pairs
                .iter()
                .filter(|&&((x0, z0), (x1, z1))| {
                    planet.generator.biome(x0, z0) == planet.generator.biome(x1, z1)
                })
                .count();
            same as f64 / pairs.len() as f64
        };
        let (across, beside) = (alike(&seam.across), alike(&seam.beside));
        // Within the tolerance the caves and pockets have across a seam: 0.996 across the X
        // seam and 0.996 beside it, and 0.990 and 0.989 by the Z seam, with seed 2026.
        assert!(
            across >= 0.7 * beside,
            "{where_}: Biomes alike {across} across, {beside} beside"
        );
        // Within the bound for neighbours anywhere on the Planet: at most 0.9 K across the X
        // seam and 1.9 K across the Z seam, with seed 2026.
        let steepest_k = seam
            .across
            .iter()
            .map(|&((x0, z0), (x1, z1))| (planet.air_k(x0, z0) - planet.air_k(x1, z1)).abs())
            .fold(0.0, f32::max);
        assert!(
            steepest_k <= 4.0,
            "{where_}: the Atmospheres across differ by {steepest_k} K"
        );
    }
}
