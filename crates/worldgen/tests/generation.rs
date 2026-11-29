use std::cell::RefCell;
use std::collections::HashMap;

use sim::{
    Bounds, CHUNK_SIZE, Cell, CellPos, ChunkPos, ChunkSource, Element, ElementId, ElementTable,
    Phase, Simulation, WORLD_BOTTOM_Y, WORLD_TOP_Y,
};
use worldgen::Generator;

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

    assert_eq!((worldgen::RULES_REVISION, hash), (1, 0x2db2_82ec_ade3_9fe9));
}

#[test]
fn the_first_planets_terrain_is_pinned_until_world_saves_use_it() {
    // Step 31 (`docs/plans/31-default-wrapped-planets.md`) makes this generator the one World
    // saves regenerate untouched terrain from, and bumps `worldgen::RULES_REVISION` then. Until
    // then, this pins its output, so changes to it are deliberate. If this fails, the first
    // Planet's terrain has changed: pin the new fingerprint, and once saves use it, bump the
    // revision with it.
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

    assert_eq!((worldgen::RULES_REVISION, hash), (1, 0xef76_df5f_5ee5_6db4));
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
        for cell in generator.generate(chunk) {
            assert_eq!(cell.element, oxygen, "{chunk:?} holds {cell:?}");
            // Oxygen's Density is 1.43 kg/m³, so a 1 m³ Cell holds 1.43 kg = 1,430 g.
            assert_eq!(cell.mass_grams, 1_430, "{chunk:?} holds {cell:?}");
            // The Atmosphere is generated at 293 K; the tolerance only allows for rounding.
            assert!(
                (cell.temperature_k - 293.0).abs() < 0.01,
                "{chunk:?} holds {cell:?}"
            );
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
            for cell in generator.generate(ChunkPos::new(x, y, z)) {
                if is_solid(&cell) {
                    sum_k += f64::from(cell.temperature_k);
                    count += 1;
                }
            }
        }
        // Layers of sky, and the Magma floor, hold no solid Cells.
        if count > 0 {
            layers.push((y, sum_k / f64::from(count)));
        }
    }

    // The ground spans 1024 Cells below y = 0 (32 layers), less the floor layer, plus whatever
    // the hills above y = 0 add.
    assert!(
        layers.len() >= 31,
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
fn the_bottom_chunk_layer_is_magma() {
    let elements = shipped_elements();
    let magma = elements.id_of("Magma").unwrap();
    let generator = generator(5);
    for (x, z) in [(0, 0), (-1, 3), (17, -40), (-200, -9)] {
        let chunk = ChunkPos::new(x, BOTTOM_CHUNK_Y, z);
        for cell in generator.generate(chunk) {
            assert_eq!(cell.element, magma, "{chunk:?} holds {cell:?}");
        }
    }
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
    // Near the surface; around the depth where Water pockets give way to Steam (about 70 Cells
    // down); and on the floor, where Granite gives way to Magma.
    let planet = worldgen::FIRST_PLANET_BOUNDS;
    let sandbox = |focus| (focus, None);
    // And on the first Planet: astride its corner, near the surface, and on its floor, astride the
    // X seam, where the Magma band lies on Bedrock.
    let on_planet = |focus| (focus, Some(planet));
    for (focus, bounds) in [
        sandbox(CellPos::new(0, 0, 0)),
        sandbox(CellPos::new(40, -64, -25)),
        sandbox(CellPos::new(-30, WORLD_BOTTOM_Y + 24, 10)),
        on_planet(CellPos::new(0, 0, 0)),
        on_planet(CellPos::new(511, WORLD_BOTTOM_Y + 24, 200)),
    ] {
        let mut sim = match bounds {
            None => Simulation::with_source(elements.clone(), Box::new(generator(8))),
            Some(bounds) => Simulation::with_bounds(
                elements.clone(),
                Box::new(planet_generator(8, bounds)),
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
        // turns one Element's Mass into another's. No gas reaches the ceiling from here.
        assert_eq!(
            grams_by_element(&sim),
            before,
            "around {focus:?}, the first Tick changed some Element's total Mass"
        );
        assert_eq!(sim.stats().mass_lost_to_space_grams, 0);
    }
}

// Added during implementation, at the same seam.

#[test]
fn underground_there_are_oxygen_caves_and_pockets_of_water_steam_carbon_dioxide_and_hydrogen() {
    let elements = shipped_elements();
    let generator = generator(9);
    let mut grams_by_element: HashMap<&str, u64> = HashMap::new();
    // Below y = -40, the lowest the surface reaches, down to just above the floor.
    for y in (BOTTOM_CHUNK_Y + 1)..-2 {
        for (x, z) in [(0, 0), (5, -3), (-11, 8)] {
            for cell in generator.generate(ChunkPos::new(x, y, z)) {
                *grams_by_element
                    .entry(&elements.get(cell.element).name)
                    .or_default() += u64::from(cell.mass_grams);
            }
        }
    }
    // Water deeper than about 70 Cells is past its boiling point, 373.15 K, so it comes out as
    // Steam; shallower Water stays Water.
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
        panic!("built a generator without Magma, Carbon Dioxide or Hydrogen");
    };

    let mut names = missing.names.clone();
    names.sort_unstable();
    assert_eq!(names, ["Carbon Dioxide", "Hydrogen", "Magma"]);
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

    /// How many Cells of Dirt lie at `x`, `z`.
    fn dirt_depth(&self, x: i32, z: i32) -> usize {
        (-64..64)
            .filter(|&y| self.name(CellPos::new(x, y, z)) == "Dirt")
            .count()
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
/// away, and deep underground. All lie in Chunk layer −2 or below, y = −33 and down, so each holds
/// ground whatever the seed: the surface never lies below y = −40.
fn planet_chunks(bounds: Bounds) -> Vec<ChunkPos> {
    let [around_x, around_z] = bounds.wrap_chunks().unwrap().map(|chunks| chunks as i32);
    let (last_x, last_z) = (around_x - 1, around_z - 1);
    vec![
        ChunkPos::new(0, -2, 0),
        ChunkPos::new(last_x, -2, last_z),
        ChunkPos::new(last_x, -2, 1),
        ChunkPos::new(1, -2, last_z),
        ChunkPos::new(around_x / 2, -3, around_z / 2),
        ChunkPos::new(2, -12, 3),
    ]
}

#[test]
fn the_first_planet_is_16_chunks_around_from_a_floor_at_y_minus_1024_up_to_256() {
    assert_eq!(
        worldgen::FIRST_PLANET_BOUNDS,
        Bounds::wrapped(16, 16)
            .with_vertical_limits(-1024, 256)
            .with_floor()
    );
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
fn a_planets_floor_is_bedrock_that_conducts_no_heat_and_never_transitions_under_the_magma_band() {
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
        let floor = CellPos::new(x, -1024, z);
        assert_eq!(planet.name(floor), "Bedrock", "{floor:?}");
        // Bedrock's Density is 3000 kg/m³, so a 1 m³ Cell holds 3,000 kg = 3,000,000 g.
        assert_eq!(planet.cell(floor).mass_grams, 3_000_000, "{floor:?}");
        // The rest of the bottom Chunk layer, y = −1023 to −993, is the deep Magma band.
        for y in -1023..=-993 {
            let pos = CellPos::new(x, y, z);
            assert_eq!(planet.name(pos), "Magma", "{pos:?}");
        }
    }
    let bedrock = planet
        .elements
        .get(planet.cell(CellPos::new(0, -1024, 0)).element);
    assert_eq!(bedrock.phase, Phase::Solid);
    assert_eq!(bedrock.conductivity, 0.0);
    assert_eq!((&bedrock.low, &bedrock.high), (&None, &None));
}

#[test]
fn the_floor_and_the_magma_band_follow_a_planets_own_bottom() {
    let deep = Bounds::wrapped(3, 5).with_vertical_limits(-2048, 128);
    let shallow = Bounds::wrapped(3, 5).with_vertical_limits(-256, 128);
    let (deep_floor, shallow_floor) = (deep.with_floor(), shallow.with_floor());
    for (x, z) in [(0, 0), (95, 159), (40, 70)] {
        let at = |y| CellPos::new(x, y, z);

        let planet = Planet::new(14, deep_floor);
        assert_eq!(planet.name(at(-2048)), "Bedrock");
        assert_eq!(planet.name(at(-2047)), "Magma");
        assert_eq!(planet.name(at(-2017)), "Magma");
        // The first Planet's floor is ground here.
        assert_ne!(planet.name(at(-1024)), "Bedrock");

        // The band 255 Cells down, under a surface within 40 Cells of y = 0, is at most
        // 288 + 1.2 × 295 = 642 K: far below Magma's freezing point of 1400 K, so it comes out as
        // Igneous Rock, as the Phase Transition rules make it.
        let planet = Planet::new(14, shallow_floor);
        assert_eq!(planet.name(at(-256)), "Bedrock");
        assert_eq!(planet.name(at(-255)), "Igneous Rock");
        assert_eq!(planet.name(at(-225)), "Igneous Rock");

        // Without a floor, the band reaches the bottom layer.
        let planet = Planet::new(14, deep);
        assert_eq!(planet.name(at(-2048)), "Magma");
    }
}

#[test]
fn only_a_planet_with_a_floor_needs_bedrock() {
    let mut elements = ElementTable::new();
    for name in [
        "Oxygen",
        "Dirt",
        "Granite",
        "Magma",
        "Water",
        "Carbon Dioxide",
        "Hydrogen",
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
            let step = |&((x0, z0), (x1, z1)): &ColumnPair| {
                let surface = (planet.surface_y(x0, z0) - planet.surface_y(x1, z1)).abs();
                let dirt = planet
                    .dirt_depth(x0, z0)
                    .abs_diff(planet.dirt_depth(x1, z1));
                (surface, dirt)
            };
            let across: Vec<(i32, usize)> = seam.across.iter().map(step).collect();
            let beside: Vec<(i32, usize)> = seam.beside.iter().map(step).collect();
            let where_ = format!("{bounds:?}, {}", seam.name);

            // Hills a few hundred Cells across and 40 high climb a Cell every few Cells, so a
            // step between neighbours is 0 or 1 Cells, and now and then 2.
            let highest = across.iter().map(|&(surface, _)| surface).max().unwrap();
            assert!(highest <= 2, "{where_}: a step of {highest} Cells");
            let thickest = across.iter().map(|&(_, dirt)| dirt).max().unwrap();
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
                mean(across.iter().map(|&(_, dirt)| dirt as f64)),
                mean(beside.iter().map(|&(_, dirt)| dirt as f64)),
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
    for bounds in [worldgen::FIRST_PLANET_BOUNDS, uneven_planet()] {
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
    let planet = Planet::new(2026, worldgen::FIRST_PLANET_BOUNDS);
    // The share of Cells in caves and in pockets, over four columns of Chunks, from y = -65 down
    // to -640: well below the Dirt, and above the deep ground hot enough to melt Granite.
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
