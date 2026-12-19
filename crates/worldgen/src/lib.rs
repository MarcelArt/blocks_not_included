//! World generation, one Chunk at a time, deterministic per seed: for the Sim Sandbox, and for a
//! Planet whose x and z wrap (`docs/plans/30-generate-wrapped-terrain.md`).
//!
//! Rolling hills around y = 0 under an Oxygen Atmosphere, split into Biomes a few hundred Cells
//! across (`biome.rs`): Temperate Grass over a few Cells of Dirt, Desert Sand over Sandstone, and
//! a Tundra Ice sheet over Dirt, each under an Atmosphere at its own temperature, blending into
//! each other across their borders, and always Temperate around spawn. Under them lies Granite
//! that warms with depth from its Biome's surface temperature, riddled with Oxygen-filled caves
//! and small pockets of Water, Carbon Dioxide and Hydrogen, and veined with ore at fixed heights:
//! Coal near the surface, Copper and Iron deeper, and Gold deepest, down to y = −116, just over
//! the shell of a world 128 Cells deep; and at the bottom of the world, a band of Magma at 1600 K
//! under a shell of Perlite, which keeps the band's heat in. A Planet's terrain is the same, but
//! repeats every lap along x and z, with no break at its seams, and a Planet with a floor has
//! Bedrock under the Magma. The values are in `layout.rs`.
//!
//! Every Cell comes out already past any Phase Transition its temperature calls for
//! (`transitions.rs`), and full: Density × 1 m³, which for a gas is roughly one atmosphere.
//!
//! Vocabulary is defined in `CONTEXT.md` at the repository root.

mod biome;

mod layout;

mod transitions;

use std::fmt;

use sim::{Bounds, CHUNK_SIZE, Cell, CellPos, ChunkPos, ChunkSource, ElementId, ElementTable};

pub use biome::Biome;

use layout::{
    Column, MAGMA_BAND_CELLS, MAGMA_TEMPERATURE_K, Ore, PERLITE_SHELL_CELLS, Pocket, Terrain,
};

use transitions::Transitions;

/// The revision of the generation rules: which Cells a seed and a table of Elements generate.
///
/// A World save stores only the Chunks that differ from generated terrain and regenerates the
/// rest from its World Seed (ADR 0005), so a save can be loaded only under the rules it was made
/// with. Bump this whenever the same seed and Elements would generate different Cells; the test
/// `the_generated_terrain_is_pinned_to_the_rules_revision` fails until you do. Changes that
/// generate the same Cells, such as speeding the generator up, keep saves compatible.
pub const RULES_REVISION: u32 = 5;

/// The gas that fills the Atmosphere of every generated world, by name.
pub const ATMOSPHERE_GAS: &str = OXYGEN;

/// The Elements the layout uses, by name.
const OXYGEN: &str = "Oxygen";
const DIRT: &str = "Dirt";
const GRANITE: &str = "Granite";
const MAGMA: &str = "Magma";
const PERLITE: &str = "Perlite";
const WATER: &str = "Water";
const CARBON_DIOXIDE: &str = "Carbon Dioxide";
const HYDROGEN: &str = "Hydrogen";
const COAL_ORE: &str = "Coal Ore";
const COPPER_ORE: &str = "Copper Ore";
const IRON_ORE: &str = "Iron Ore";
const GOLD_ORE: &str = "Gold Ore";
const GRASS: &str = "Grass";
const SAND: &str = "Sand";
const SANDSTONE: &str = "Sandstone";
const ICE: &str = "Ice";

const BEDROCK: &str = "Bedrock";

/// Generates the Sim Sandbox world, or a Planet's, one Chunk at a time.
///
/// A Chunk's Cells depend only on the seed, the bounds and the Chunk's canonical address: the
/// generator holds no mutable state, so neither the order Chunks are generated in nor the address
/// a Chunk is asked for by makes any difference.
pub struct Generator {
    terrain: Terrain,
    bounds: Bounds,
    /// The y of the floor, and its Element: Bedrock. Only a Planet with a floor has one.
    floor: Option<(i32, ElementId)>,
    /// The y just above the Magma band at the bottom of the world.
    magma_top_y: i32,
    /// The y just above the Perlite shell over the Magma band.
    perlite_top_y: i32,
    oxygen: ElementId,
    dirt: ElementId,
    granite: ElementId,
    magma: ElementId,
    perlite: ElementId,
    water: ElementId,
    carbon_dioxide: ElementId,
    hydrogen: ElementId,
    coal_ore: ElementId,
    copper_ore: ElementId,
    iron_ore: ElementId,
    gold_ore: ElementId,
    grass: ElementId,
    sand: ElementId,
    sandstone: ElementId,
    ice: ElementId,
    transitions: Transitions,
    /// The Mass of a full Cell of each Element, indexed by [`ElementId::index`].
    full_mass_grams: Vec<u32>,
}

/// How far the first generated Planet reaches (`docs/phase-3-plans.md`): 16 Chunks around along x
/// and z, 512 Cells, as the prototype Planet is; and from a Bedrock floor at y = −128 up to
/// y = 256, the sandbox's vertical limits ([`sim::WORLD_BOTTOM_Y`], [`sim::WORLD_TOP_Y`]).
pub const FIRST_PLANET_BOUNDS: Bounds = Bounds::wrapped(16, 16)
    .with_vertical_limits(sim::WORLD_BOTTOM_Y, sim::WORLD_TOP_Y)
    .with_floor();

impl Generator {
    /// A generator for the world with `seed`, made of Elements from `elements`.
    ///
    /// Fails if `elements` lacks any Element the layout uses, naming every one it lacks.
    pub fn new(seed: u64, elements: &ElementTable) -> Result<Generator, MissingElements> {
        Self::with_bounds(seed, elements, Bounds::INFINITE)
    }

    /// A generator for the world with `seed`, reaching as far as `bounds` say, made of Elements
    /// from `elements`. With [`Bounds::INFINITE`], it is the sandbox's, as [`new`](Self::new)
    /// makes.
    ///
    /// Around a Planet, the terrain repeats every lap along x and z, and joins up across the
    /// seams as it does anywhere else. The generator may be asked for a Chunk by any of its
    /// addresses, and generates the same Cells for each. A floor, if `bounds` have one, is
    /// Bedrock: it fills the bottom layer of Cells at the temperature of the ground there, which
    /// Bedrock never conducts. The Magma band lies just above the floor, or in the bottom layers
    /// within `bounds` if there is none, and the Perlite shell just above the band.
    ///
    /// Fails if `elements` lacks any Element the layout uses, Bedrock included if `bounds` have a
    /// floor, naming every one it lacks.
    pub fn with_bounds(
        seed: u64,
        elements: &ElementTable,
        bounds: Bounds,
    ) -> Result<Generator, MissingElements> {
        let mut missing = Vec::new();
        let mut find = |name: &'static str| {
            elements.id_of(name).unwrap_or_else(|| {
                missing.push(name);
                ElementId::VACUUM
            })
        };
        // With a floor, the band starts just above it; without one, at the bottom layer.
        let band_bottom_y = bounds.bottom_y() + i32::from(bounds.floor_y().is_some());
        let magma_top_y = band_bottom_y + MAGMA_BAND_CELLS;
        let generator = Generator {
            terrain: Terrain::new(seed, bounds),
            bounds,
            floor: bounds.floor_y().map(|y| (y, find(BEDROCK))),
            magma_top_y,
            perlite_top_y: magma_top_y + PERLITE_SHELL_CELLS,
            oxygen: find(OXYGEN),
            dirt: find(DIRT),
            granite: find(GRANITE),
            magma: find(MAGMA),
            perlite: find(PERLITE),
            water: find(WATER),
            carbon_dioxide: find(CARBON_DIOXIDE),
            hydrogen: find(HYDROGEN),
            coal_ore: find(COAL_ORE),
            copper_ore: find(COPPER_ORE),
            iron_ore: find(IRON_ORE),
            gold_ore: find(GOLD_ORE),
            grass: find(GRASS),
            sand: find(SAND),
            sandstone: find(SANDSTONE),
            ice: find(ICE),
            transitions: Transitions::new(elements),
            full_mass_grams: elements
                .iter()
                .map(|(_, element)| full_mass_grams(element.density))
                .collect(),
        };
        missing_from(missing).map(|()| generator)
    }

    /// The Biome of the column at `x`, `z`, by any of its addresses: what decides its surface
    /// Elements. Near a border, its temperatures blend with the neighbouring Biome's.
    pub fn biome(&self, x: i32, z: i32) -> Biome {
        let pos = self.bounds.canonical_cell(CellPos::new(x, 0, z));
        self.terrain.column(pos.x, pos.z).biome
    }

    /// The Cell at `pos`, in `column`: the Element the layout intends for it, after any Phase
    /// Transitions its temperature calls for, and full.
    fn cell(&self, pos: CellPos, column: &Column) -> Cell {
        let (intended, temperature_k) = self.intended(pos, column);
        let element = self.transitions.follow(intended, temperature_k);
        Cell {
            element,
            mass_grams: self.full_mass_grams[usize::from(element.index())],
            temperature_k,
        }
    }

    /// The Element the layout intends for the Cell at `pos`, in `column`, and its temperature.
    ///
    /// A floor is Bedrock wherever the surface lies. Above the surface is the Atmosphere, at the
    /// column's temperature. Below it, the Magma band comes first, at its own temperature, then
    /// the Perlite shell, then caves, then the Biome's surface layers, and pockets only replace
    /// the Granite under those, then ore whatever Granite is left. Caves never carve into the band
    /// or the shell; in a gap in the shell, its Cells are ground like any other, though too deep
    /// for any ore.
    fn intended(&self, pos: CellPos, column: &Column) -> (ElementId, f32) {
        let depth = column.surface_y - pos.y;
        if let Some((_, bedrock)) = self.floor.filter(|&(floor_y, _)| pos.y == floor_y) {
            return (bedrock, column.ground_k(depth));
        }
        if depth < 0 {
            return (self.oxygen, column.air_k);
        }
        if pos.y < self.magma_top_y {
            return (self.magma, MAGMA_TEMPERATURE_K);
        }
        let element = if pos.y < self.perlite_top_y && !column.shell_gap {
            self.perlite
        } else if self.terrain.is_cave(column, pos.y, depth) {
            self.oxygen
        } else if let Some(layer) = self.surface_layer(pos, column, depth) {
            layer
        } else {
            match self.terrain.pocket(column, pos.y) {
                Some(Pocket::Water) => self.water,
                Some(Pocket::CarbonDioxide) => self.carbon_dioxide,
                Some(Pocket::Hydrogen) => self.hydrogen,
                None => match self.terrain.ore(column, pos.y) {
                    Some(Ore::Coal) => self.coal_ore,
                    Some(Ore::Copper) => self.copper_ore,
                    Some(Ore::Iron) => self.iron_ore,
                    Some(Ore::Gold) => self.gold_ore,
                    None => self.granite,
                },
            }
        };
        (element, column.ground_k(depth))
    }

    /// The Element of the column's Biome's surface layers at `pos`, `depth` Cells below the
    /// surface, if it lies in them: Grass over Dirt in the Temperate, Sand over Sandstone in the
    /// Desert, and an Ice sheet over Dirt in the Tundra. Every Biome's top layer is as thick as
    /// the Dirt would be.
    ///
    /// The Ice sheet comes out as Water where a border's blended temperature is above its melting
    /// point. Grass never withers into Dirt: the Desert's ground starts at 313 K, under the 333 K
    /// it withers at.
    fn surface_layer(&self, pos: CellPos, column: &Column, depth: i32) -> Option<ElementId> {
        // The Ice sheet is 2 Cells thick where the layer is 4 or 5 Cells thick, else 1, so at
        // least 2 Cells of Dirt lie under it.
        let ice_sheet = if column.dirt_depth >= 4 { 2 } else { 1 };
        let layer = match column.biome {
            Biome::Temperate if depth == 0 => self.grass,
            Biome::Tundra if depth < ice_sheet => self.ice,
            Biome::Temperate | Biome::Tundra if depth < column.dirt_depth => self.dirt,
            // Loose Sand over a cave would fall on the first Tick, so it comes out as Sandstone.
            Biome::Desert if depth < column.dirt_depth => {
                if self.terrain.is_cave(column, pos.y - 1, depth + 1) {
                    self.sandstone
                } else {
                    self.sand
                }
            }
            Biome::Desert if depth < column.dirt_depth + column.sandstone_depth => self.sandstone,
            _ => return None,
        };
        Some(layer)
    }
}

impl ChunkSource for Generator {
    fn generate(&self, chunk: ChunkPos) -> Vec<Cell> {
        let size = CHUNK_SIZE as i32;
        let origin = self.bounds.canonical_chunk(chunk).origin();
        // In the order Cells are listed within a layer: x fastest, then z.
        let columns: Vec<(i32, i32, Column)> = (origin.z..origin.z + size)
            .flat_map(|z| (origin.x..origin.x + size).map(move |x| (x, z)))
            .map(|(x, z)| (x, z, self.terrain.column(x, z)))
            .collect();
        let mut cells = Vec::with_capacity(columns.len() * CHUNK_SIZE);
        for y in origin.y..origin.y + size {
            for (x, z, column) in &columns {
                cells.push(self.cell(CellPos::new(*x, y, *z), column));
            }
        }
        cells
    }
}

/// The Mass of a full Cell of an Element with `density`: Density × 1 m³, and at least 1 g.
pub(crate) fn full_mass_grams(density: f32) -> u32 {
    // kg/m³ × 1 m³ × 1000 g/kg, rounded the way the simulation rounds a liquid's Capacity.
    ((f64::from(density) * 1_000.0).round() as u32).max(1)
}

/// Why a [`Generator`] could not be built: the Element table lacks Elements the layout uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingElements {
    /// The name of every Element the table lacks.
    pub names: Vec<&'static str>,
}

impl fmt::Display for MissingElements {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "world generation needs Elements the table lacks: ")?;
        for (i, name) in self.names.iter().enumerate() {
            let separator = if i == 0 { "" } else { ", " };
            write!(f, "{separator}{name:?}")?;
        }
        Ok(())
    }
}

impl std::error::Error for MissingElements {}

/// An error naming each Element in `missing`, if there are any.
pub(crate) fn missing_from(missing: Vec<&'static str>) -> Result<(), MissingElements> {
    if missing.is_empty() {
        Ok(())
    } else {
        Err(MissingElements { names: missing })
    }
}
