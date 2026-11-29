//! The prototype Planet (`docs/plans/26-wrapped-planet.md`): a small, flat surface whose x and z
//! wrap, for trying out the wrap from the ground. It is 16 Chunks around along x and z, 512 Cells.
//!
//! Its ground is Dirt over Granite, with its top layer at y = −1, under an Oxygen Atmosphere, so
//! a body stands at y = 0. Two walkways of Granite set flush in the ground run all the way around:
//! the X walkway along x, at z = 8 to 11, across the X seam, and the Z walkway along z, at x = 8
//! to 11, across the Z seam. The player starts where they cross, near the corner where the seams
//! meet. Landmarks stand on and beside the seams, so a gap, a duplicate or a jump at a seam shows,
//! and one on the far side of the Planet, half a lap from both: see [`PrototypePlanet::LANDMARKS`].
//!
//! Since `docs/plans/27-wrapped-simulation.md` its clock runs, and it reaches from y = −32 up to
//! 128, unlike the sandbox. Its bottom layer is a floor of Bedrock, which conducts no heat and
//! never transitions, and which no Edit changes ([`PrototypePlanet::BOUNDS`]). Three small
//! demonstrations near the corner start with Water, gas and heat on one side of a seam, to cross
//! it once the clock runs: see [`PrototypePlanet::DEMONSTRATIONS`]. It shares nothing with the
//! sandbox's world generator, whose floor is Magma.
//!
//! Everything is laid out by canonical address (`sim::Bounds`), and the source wraps whatever
//! address it is asked for, so a Chunk is the same by any of its addresses.

use sim::{Bounds, CHUNK_SIZE, Cell, CellPos, ChunkPos, ChunkSource, ElementId, ElementTable};

use worldgen::MissingElements;

/// The Element of the Planet's floor.
const BEDROCK: &str = "Bedrock";

/// Cells around the Planet along x and z.
const AROUND: i32 = 512;

/// The y of the Planet's bottom layer of Cells, its floor, and the y just above its top layer.
const BOTTOM_Y: i32 = -32;
const TOP_Y: i32 = 128;

/// The y of the ground's top layer of Cells. A body stands on it at y = 0.
const GROUND_TOP_Y: i32 = -1;
/// How many Cells of Dirt lie on the Granite, from the ground's top layer down.
const DIRT_DEPTH: i32 = 3;

/// Along the axis across a walkway, the Cells it covers.
const WALKWAY: std::ops::RangeInclusive<i32> = 8..=11;

/// The temperature of the ground and of the pond: neither Water nor anything else is near a Phase
/// Transition.
const GROUND_TEMPERATURE_K: f32 = 288.0;
/// The temperature of the Atmosphere, as in the sandbox.
const ATMOSPHERE_TEMPERATURE_K: f32 = 293.0;
/// The heat slab's two halves: well short of Granite's melting point, 1500 K, and where the
/// Temperature Overlay's colours lie closest together, a few kelvin apart.
const HOT_SLAB_K: f32 = 1_200.0;
const COLD_SLAB_K: f32 = 275.0;

/// A landmark of the prototype Planet: what it is called, and a Cell of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landmark {
    pub name: &'static str,
    /// The canonical address of a Cell of the landmark at its foot, as near its middle as it has
    /// one.
    pub pos: CellPos,
}

/// The prototype Planet's terrain, one Chunk at a time. See the module documentation.
pub struct PrototypePlanet {
    oxygen: Cell,
    dirt: Cell,
    granite: Cell,
    igneous_rock: Cell,
    water: Cell,
    carbon_dioxide: Cell,
    bedrock: Cell,
}

impl PrototypePlanet {
    /// How far the Planet reaches: 16 Chunks around along x and z, from its floor at y = −32 up
    /// to y = 128. No Edit changes its floor.
    pub const BOUNDS: Bounds = Bounds::wrapped(16, 16)
        .with_vertical_limits(BOTTOM_Y, TOP_Y)
        .with_floor();

    /// Where the player's feet start: on the crossing of the two walkways, 10 Cells from each
    /// seam.
    pub const SPAWN: CellPos = CellPos::new(10, 0, 10);

    /// The landmarks, each unlike the others in shape, and each unlike those near it in Element.
    ///
    /// - **Corner pillar**: Igneous Rock, 4 Cells square and 16 tall, centred on the corner where
    ///   the seams meet, a quarter of it in each of the four Chunks there.
    /// - **X seam gate**: a Granite arch over the X walkway, its posts and lintel straddling the X
    ///   seam, so the walkway passes under it as it crosses.
    /// - **Z seam pond**: Water 8 Cells square and 2 deep, set in the ground beside the Z
    ///   walkway, straddling the Z seam.
    /// - **Halfway obelisk**: Igneous Rock, 3 Cells square and 32 tall, beside the X walkway half
    ///   a lap from the X seam.
    /// - **Far-side pyramid**: Granite in 8 steps, 15 Cells square at its foot, half a lap from
    ///   both seams: the one landmark well away from them, for flights to the far side of the
    ///   Planet (`docs/plans/28-seamless-planetary-flight.md`).
    pub const LANDMARKS: [Landmark; 5] = [
        Landmark {
            name: "Corner pillar",
            pos: CellPos::new(0, 0, 0),
        },
        Landmark {
            name: "X seam gate",
            pos: CellPos::new(0, 0, 12),
        },
        Landmark {
            name: "Z seam pond",
            pos: CellPos::new(20, -1, 0),
        },
        Landmark {
            name: "Halfway obelisk",
            pos: CellPos::new(256, 0, 19),
        },
        Landmark {
            name: "Far-side pyramid",
            pos: CellPos::new(256, 0, 256),
        },
    ];

    /// Three demonstrations near the corner, each starting with something on one side of a seam
    /// for a Tick to carry across it. Each lists the canonical address of a Cell on its starting
    /// side, beside the seam.
    ///
    /// - **X seam basin**: a pit 12 Cells along x, straddling the X seam, 4 across and 4 deep, set
    ///   in the ground beside the X walkway. Water fills it before the seam, x = −6 to −1, and
    ///   Oxygen past it, open to the Atmosphere: the Water spills across, pushing the Oxygen out.
    /// - **Z seam gas chamber**: a sealed Granite box straddling the Z seam, inside 4 Cells along
    ///   x, 8 along z and 4 tall, on the ground. Carbon Dioxide fills it before the seam, z = −4 to
    ///   −1, and Vacuum past it: the gas spreads across. The Mass Overlay shows it.
    /// - **X seam heat slab**: Granite 8 Cells along x, straddling the X seam, 4 across and 2 tall,
    ///   on the ground: at 1200 K before the seam and 275 K past it. The Temperature Overlay shows
    ///   heat crossing.
    pub const DEMONSTRATIONS: [Landmark; 3] = [
        Landmark {
            name: "X seam basin",
            pos: CellPos::new(511, -4, 21),
        },
        Landmark {
            name: "Z seam gas chamber",
            pos: CellPos::new(30, 1, 511),
        },
        Landmark {
            name: "X seam heat slab",
            pos: CellPos::new(511, 0, 492),
        },
    ];

    /// The prototype Planet, made of Elements from `elements`.
    ///
    /// Fails if `elements` lacks any Element the Planet is made of, naming every one it lacks.
    pub fn new(elements: &ElementTable) -> Result<Self, MissingElements> {
        let mut missing = Vec::new();
        let mut find = |name: &'static str, temperature_k: f32| {
            let element = elements.id_of(name).unwrap_or_else(|| {
                missing.push(name);
                ElementId::VACUUM
            });
            Cell {
                element,
                mass_grams: ((f64::from(elements.get(element).density) * 1000.0).round() as u32)
                    .max(1),
                temperature_k,
            }
        };
        let planet = Self {
            oxygen: find("Oxygen", ATMOSPHERE_TEMPERATURE_K),
            dirt: find("Dirt", GROUND_TEMPERATURE_K),
            granite: find("Granite", GROUND_TEMPERATURE_K),
            igneous_rock: find("Igneous Rock", GROUND_TEMPERATURE_K),
            water: find("Water", GROUND_TEMPERATURE_K),
            carbon_dioxide: find("Carbon Dioxide", ATMOSPHERE_TEMPERATURE_K),
            bedrock: find(BEDROCK, GROUND_TEMPERATURE_K),
        };
        if missing.is_empty() {
            Ok(planet)
        } else {
            Err(MissingElements { names: missing })
        }
    }

    /// The Cell at `pos`, a canonical address.
    fn cell(&self, pos: CellPos) -> Cell {
        // Around each seam, x and z from −256 to 255, so a landmark across it is one range.
        let (x, z) = (centred(pos.x), centred(pos.z));
        let y = pos.y;
        if y == BOTTOM_Y {
            return self.bedrock;
        }
        if let Some(cell) = self
            .landmark(x, y, z)
            .or_else(|| self.demonstration(x, y, z))
        {
            return cell;
        }
        if y > GROUND_TOP_Y {
            self.oxygen
        } else if y == GROUND_TOP_Y && (WALKWAY.contains(&x) || WALKWAY.contains(&z)) {
            self.granite
        } else if y > GROUND_TOP_Y - DIRT_DEPTH {
            self.dirt
        } else {
            self.granite
        }
    }

    /// The landmark's Cell at `x`, `y`, `z`, centred on the seams, if a landmark fills it.
    fn landmark(&self, x: i32, y: i32, z: i32) -> Option<Cell> {
        let within = |at: i32, low: i32, high: i32| (low..=high).contains(&at);
        // The corner pillar.
        if within(x, -2, 1) && within(z, -2, 1) && within(y, 0, 15) {
            return Some(self.igneous_rock);
        }
        // The X seam gate: two posts either side of the walkway, and a lintel over it.
        let post = within(z, 6, 7) || within(z, 12, 13);
        let lintel = within(z, 6, 13) && within(y, 6, 7);
        if within(x, -1, 0) && ((post && within(y, 0, 5)) || lintel) {
            return Some(self.granite);
        }
        // The Z seam pond.
        if within(x, 16, 23) && within(z, -4, 3) && within(y, GROUND_TOP_Y - 1, GROUND_TOP_Y) {
            return Some(self.water);
        }
        // The halfway obelisk, which straddles x = 256, where `centred` jumps from 255 to −256.
        if within(x.rem_euclid(AROUND), 255, 257) && within(z, 18, 20) && within(y, 0, 31) {
            return Some(self.igneous_rock);
        }
        // The far-side pyramid, half a lap from both seams: each step a Cell narrower on every
        // side than the one below.
        let (from_x, from_z) = (x.rem_euclid(AROUND) - 256, z.rem_euclid(AROUND) - 256);
        if within(y, 0, 7) && from_x.abs().max(from_z.abs()) <= 7 - y {
            return Some(self.granite);
        }
        None
    }

    /// The demonstration's Cell at `x`, `y`, `z`, centred on the seams, if a demonstration fills
    /// it.
    fn demonstration(&self, x: i32, y: i32, z: i32) -> Option<Cell> {
        let within = |at: i32, low: i32, high: i32| (low..=high).contains(&at);
        // The X seam basin: Water before the seam, Oxygen past it.
        if within(x, -6, 5) && within(z, 20, 23) && within(y, GROUND_TOP_Y - 3, GROUND_TOP_Y) {
            return Some(if x < 0 { self.water } else { self.oxygen });
        }
        // The Z seam gas chamber: Granite walls and roof round Carbon Dioxide before the seam,
        // and Vacuum past it. The ground is its floor.
        if within(x, 28, 33) && within(z, -5, 4) && within(y, 0, 4) {
            let inside = within(x, 29, 32) && within(z, -4, 3) && y < 4;
            return Some(match (inside, z < 0) {
                (false, _) => self.granite,
                (true, true) => self.carbon_dioxide,
                (true, false) => Cell::VACUUM,
            });
        }
        // The X seam heat slab: hot before the seam, cold past it.
        if within(x, -4, 3) && within(z, -21, -18) && within(y, 0, 1) {
            let temperature_k = if x < 0 { HOT_SLAB_K } else { COLD_SLAB_K };
            return Some(Cell {
                temperature_k,
                ..self.granite
            });
        }
        None
    }
}

impl ChunkSource for PrototypePlanet {
    fn generate(&self, chunk: ChunkPos) -> Vec<Cell> {
        let origin = Self::BOUNDS.canonical_chunk(chunk).origin();
        let size = CHUNK_SIZE as i32;
        // In the order Cells are listed: x fastest, then z, then y.
        (origin.y..origin.y + size)
            .flat_map(|y| {
                (origin.z..origin.z + size)
                    .flat_map(move |z| (origin.x..origin.x + size).map(move |x| (x, y, z)))
            })
            .map(|(x, y, z)| self.cell(CellPos::new(x, y, z)))
            .collect()
    }
}

/// A canonical x or z, from 0 to 511, as the distance from the nearest seam: from −256 to 255.
fn centred(at: i32) -> i32 {
    (at + AROUND / 2).rem_euclid(AROUND) - AROUND / 2
}
