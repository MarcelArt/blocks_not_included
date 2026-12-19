//! The layout of the Sim Sandbox's world and of a Planet's: where the surface lies, which Biome
//! each column lies in and how warm it starts, and what fills the world above and below the
//! surface. The values come from the design session (`docs/plans/07-world-generation.md`) and
//! later steps. A Planet samples the same fields, blended so that they repeat every lap along x
//! and z ([`Samples`]).

use std::ops::RangeInclusive;

use fastnoise_lite::{FastNoiseLite, FractalType, NoiseType};
use sim::{Bounds, CHUNK_SIZE};

use crate::biome::Biome;

/// The Magma band at the bottom of the world is this many Cells thick, just above the floor if
/// there is one.
pub(crate) const MAGMA_BAND_CELLS: i32 = 8;

/// The Magma band's temperature, whatever its depth: well above Magma's freezing point of
/// 1400 K, so it comes out molten however shallow the floor is.
pub(crate) const MAGMA_TEMPERATURE_K: f32 = 1600.0;

/// The Perlite shell over the Magma band is this many Cells thick. It conducts almost no heat,
/// so the band stays molten and the rock above stays on its gradient.
pub(crate) const PERLITE_SHELL_CELLS: i32 = 3;

/// The shell has gaps where this 2D noise lies above [`SHELL_GAP_THRESHOLD`]: holes about 5 to
/// 16 Cells across, one every 40 or so Cells, over about 1/20 of the shell. In a gap the ground
/// comes right down to the Magma, and a cave that runs over one has Magma on its floor.
const SHELL_GAP_FREQUENCY: f32 = 1.0 / 40.0;
const SHELL_GAP_THRESHOLD: f32 = 0.85;

/// How much warmer the ground gets per Cell of depth below the surface, from its Biome's surface
/// temperature: at most 313 + 2 × 156 = 625 K just above the shell under the Desert's highest
/// hills, 40 Cells above y = 0 and 116 above the shell's top. Under the Temperate's 288 K, Water
/// pockets deeper than (373.15 − 288) / 2 ≈ 43 Cells come out as Steam; under the Desert's
/// 313 K, deeper than about 30; under the Tundra's 258 K, those shallower than
/// (272.15 − 258) / 2 ≈ 7 Cells come out as Ice.
const TEMPERATURE_GRADIENT_K_PER_CELL: f32 = 2.0;

/// The surface rolls around y = 0 by at most this many Cells up or down.
const SURFACE_AMPLITUDE_CELLS: f32 = 40.0;
/// Hills are a few hundred Cells across.
const SURFACE_FREQUENCY: f32 = 1.0 / 256.0;
const SURFACE_OCTAVES: i32 = 3;

/// The Dirt layer on top of the ground is this many Cells thick, at least and at most. Its
/// Biome may put other Elements in its place (`lib.rs`).
const DIRT_DEPTH_CELLS: (i32, i32) = (3, 5);
const DIRT_DEPTH_FREQUENCY: f32 = 1.0 / 32.0;

/// Under the Desert's Sand, Sandstone is this many Cells thick, at least and at most.
const SANDSTONE_DEPTH_CELLS: (i32, i32) = (10, 20);
const SANDSTONE_DEPTH_FREQUENCY: f32 = 1.0 / 32.0;

/// The climate field decides each column's Biome and temperatures. At this frequency its patches
/// are about 128 to 256 Cells across, so a Planet 512 Cells around holds about 4 to 8.
const CLIMATE_FREQUENCY: f32 = 1.0 / 192.0;
/// Climate below −CLIMATE_SPLIT is Tundra, above CLIMATE_SPLIT Desert, and Temperate between.
const CLIMATE_SPLIT: f32 = 0.3;
/// Temperatures blend across at least `CLIMATE_BLEND_CELLS` either side of each split: where the
/// climate changes steeply, the blend widens to match, so it spans about 32 Cells at any border.
/// It also spans at least `CLIMATE_BLEND` of climate either side, so it never narrows to nothing
/// where the climate is flat.
///
/// Measured over the first Planet with seeds 0 to 11: where a column's climate crosses a split,
/// it changes by 0.016 per Cell at the median and by up to 0.044. A blend of ±0.15 of climate
/// alone, as first planned, spans 18 Cells at the median border and 11 at the steepest tenth, and
/// neighbouring columns' Atmospheres differ by up to 8.8 K there. Blending over at least 16 Cells
/// either side, 9 borders in 10 blend over 32 Cells, the gentlest further, and neighbours differ
/// by at most 3.3 K. A floor of 0.05 rather than 0.1 lets them differ by 4.0 K.
const CLIMATE_BLEND: f32 = 0.1;
const CLIMATE_BLEND_CELLS: f32 = 16.0;
/// How far the noisy edge moves the split for surface Elements, not temperatures.
const BORDER_JITTER: f32 = 0.06;
const BORDER_JITTER_FREQUENCY: f32 = 1.0 / 24.0;
/// Within this many Cells of the spawn column, (0, 0), the climate is held Temperate, and it
/// fades in fully by `SPAWN_FADE_CELLS.1`.
const SPAWN_FADE_CELLS: (f32, f32) = (64.0, 160.0);

/// Caves are carved out where this 3D noise lies above [`CAVE_THRESHOLD`].
const CAVE_FREQUENCY: f32 = 1.0 / 48.0;
const CAVE_OCTAVES: i32 = 2;
const CAVE_THRESHOLD: f32 = 0.4;
/// Caves are this many times wider than they are tall, so they have floors to walk on.
const CAVE_FLATTENING: f64 = 2.0;
/// Within this many Cells of the surface, the threshold rises towards
/// [`CAVE_SURFACE_THRESHOLD`], so few caves break through to the Atmosphere.
const CAVE_FADE_DEPTH_CELLS: i32 = 16;
const CAVE_SURFACE_THRESHOLD: f32 = 0.8;

/// Pockets replace Granite where this 3D noise lies above [`POCKET_THRESHOLD`]: small blobs, a
/// few Cells across.
const POCKET_FREQUENCY: f32 = 1.0 / 16.0;
const POCKET_THRESHOLD: f32 = 0.7;
/// Which Element fills a pocket follows a slower noise, so each blob is mostly one Element:
/// Water below `-POCKET_KIND_SPLIT`, Hydrogen above `POCKET_KIND_SPLIT`, Carbon Dioxide between.
const POCKET_KIND_FREQUENCY: f32 = 1.0 / 64.0;
const POCKET_KIND_SPLIT: f32 = 0.2;

/// Ore replaces Granite where its blob field lies above its threshold, within its heights. Each
/// blob is a few Cells across. Rarer ores have higher thresholds.
const ORE_FREQUENCY: f32 = 1.0 / 12.0;

/// An ore, which replaces Granite here and there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ore {
    Coal,
    Copper,
    Iron,
    Gold,
}

/// Each ore, the heights it lies within, and its threshold, from rarest to most common: where
/// blobs overlap, the rarer ore wins.
///
/// Measured in the sandbox with seed 21, over 40 Chunks from y = −128 up to 31 (the test
/// `each_ore_lies_only_within_its_heights_and_some_of_each_appears`), each ore makes up this
/// share of the Granite and ore within its heights: Coal 7.3%, Copper 4.6%, Iron 4.8% and Gold
/// 2.9%.
pub(crate) const ORES: [(Ore, RangeInclusive<i32>, f32); 4] = [
    (Ore::Gold, -116..=-80, 0.80),
    (Ore::Iron, -110..=-30, 0.72),
    (Ore::Copper, -80..=-10, 0.72),
    (Ore::Coal, -50..=30, 0.62),
];

/// Seeds the noise fields; each field mixes in its own salt, so they don't line up.
mod salt {
    pub const SURFACE: u64 = 1;
    pub const DIRT_DEPTH: u64 = 2;
    pub const CAVES: u64 = 3;
    pub const POCKETS: u64 = 4;
    pub const POCKET_KINDS: u64 = 5;
    pub const SHELL_GAPS: u64 = 6;
    /// One per ore, in [`ORES`](super::ORES) order.
    pub const ORES: [u64; 4] = [7, 8, 9, 10];
    pub const CLIMATE: u64 = 11;
    pub const BORDER_JITTER: u64 = 12;
    pub const SANDSTONE_DEPTH: u64 = 13;
}

/// What a pocket is filled with, before any Phase Transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pocket {
    Water,
    CarbonDioxide,
    Hydrogen,
}

/// What lies along one vertical column of Cells.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Column {
    /// The y of the column's top ground Cell. The Atmosphere starts just above it.
    pub surface_y: i32,
    /// How many Cells of Dirt, or whatever the column's Biome puts in its place, lie on top of
    /// the Granite, from the surface down.
    pub dirt_depth: i32,
    /// In a Desert, how many Cells of Sandstone lie under the Sand.
    pub sandstone_depth: i32,
    /// The Biome that decides the column's surface Elements.
    pub biome: Biome,
    /// The temperature of the Atmosphere over the column.
    pub air_k: f32,
    /// The temperature of the ground at the surface, from which it rises with depth.
    pub surface_k: f32,
    /// Whether the column lies in a gap in the Perlite shell, where the ground above meets the
    /// Magma band.
    pub shell_gap: bool,
    /// Where the column samples each field.
    samples: Samples,
}

impl Column {
    /// The temperature of the ground `depth` Cells below the surface.
    pub fn ground_k(&self, depth: i32) -> f32 {
        self.surface_k + TEMPERATURE_GRADIENT_K_PER_CELL * depth as f32
    }
}

/// The noise fields that shape the world, all drawn from one seed.
pub(crate) struct Terrain {
    surface: FastNoiseLite,
    dirt_depth: FastNoiseLite,
    caves: FastNoiseLite,
    pockets: FastNoiseLite,
    pocket_kinds: FastNoiseLite,
    shell_gaps: FastNoiseLite,
    /// One blob field per ore, in [`ORES`] order.
    ores: [FastNoiseLite; 4],
    climate: FastNoiseLite,
    border_jitter: FastNoiseLite,
    sandstone_depth: FastNoiseLite,
    /// How many Cells around the Planet the fields repeat along x and z, or `None` for the
    /// sandbox's, which go on without end.
    around: Option<[f64; 2]>,
}

impl Terrain {
    /// The fields for the world with `seed`, reaching as far as `bounds` say.
    pub fn new(seed: u64, bounds: Bounds) -> Self {
        let mut surface = noise(seed, salt::SURFACE, SURFACE_FREQUENCY);
        surface.set_fractal_type(Some(FractalType::FBm));
        surface.set_fractal_octaves(Some(SURFACE_OCTAVES));
        let mut caves = noise(seed, salt::CAVES, CAVE_FREQUENCY);
        caves.set_fractal_type(Some(FractalType::FBm));
        caves.set_fractal_octaves(Some(CAVE_OCTAVES));
        Self {
            surface,
            dirt_depth: noise(seed, salt::DIRT_DEPTH, DIRT_DEPTH_FREQUENCY),
            caves,
            pockets: noise(seed, salt::POCKETS, POCKET_FREQUENCY),
            pocket_kinds: noise(seed, salt::POCKET_KINDS, POCKET_KIND_FREQUENCY),
            shell_gaps: noise(seed, salt::SHELL_GAPS, SHELL_GAP_FREQUENCY),
            ores: salt::ORES.map(|salt| noise(seed, salt, ORE_FREQUENCY)),
            climate: noise(seed, salt::CLIMATE, CLIMATE_FREQUENCY),
            border_jitter: noise(seed, salt::BORDER_JITTER, BORDER_JITTER_FREQUENCY),
            sandstone_depth: noise(seed, salt::SANDSTONE_DEPTH, SANDSTONE_DEPTH_FREQUENCY),
            around: bounds
                .wrap_chunks()
                .map(|chunks| chunks.map(|chunks| f64::from(chunks) * CHUNK_SIZE as f64)),
        }
    }

    /// The column of Cells at `x`, `z`: on a Planet, a canonical address.
    pub fn column(&self, x: i32, z: i32) -> Column {
        let samples = Samples::of(x, z, self.around);
        // The noise lies within -1..=1, so the surface stays within ±SURFACE_AMPLITUDE_CELLS.
        let surface = samples.sample(|x, z| self.surface.get_noise_2d(x, z));
        let surface_y = (surface * SURFACE_AMPLITUDE_CELLS).round() as i32;
        let dirt_depth = thickness(
            DIRT_DEPTH_CELLS,
            samples.sample(|x, z| self.dirt_depth.get_noise_2d(x, z)),
        );
        let sandstone_depth = thickness(
            SANDSTONE_DEPTH_CELLS,
            samples.sample(|x, z| self.sandstone_depth.get_noise_2d(x, z)),
        );
        let climate = self.climate(x, z, &samples);
        let jitter = samples.sample(|x, z| self.border_jitter.get_noise_2d(x, z));
        let biome = biome_at(climate + jitter * BORDER_JITTER);
        let blend = CLIMATE_BLEND.max(self.climate_slope(x, z) * CLIMATE_BLEND_CELLS);
        let (air_k, surface_k) = temperatures_k(climate, blend);
        let shell_gap =
            samples.sample(|x, z| self.shell_gaps.get_noise_2d(x, z)) > SHELL_GAP_THRESHOLD;
        Column {
            surface_y,
            dirt_depth,
            sandstone_depth,
            biome,
            air_k,
            surface_k,
            shell_gap,
            samples,
        }
    }

    /// The climate of the column at `x`, `z`, which samples its fields at `samples`: the climate
    /// field's own, but held at 0, Temperate, around spawn, and fading in further out.
    fn climate(&self, x: i32, z: i32, samples: &Samples) -> f32 {
        let (held, free) = SPAWN_FADE_CELLS;
        samples.sample(|x, z| self.climate.get_noise_2d(x, z))
            * smoothstep(held, free, self.distance_from_spawn(x, z))
    }

    /// How much the climate changes per Cell at the column at `x`, `z`, a canonical address on
    /// a Planet: from the columns either side of it along x and z, across a seam if need be.
    fn climate_slope(&self, x: i32, z: i32) -> f32 {
        let climate = |dx: i32, dz: i32| {
            let (x, z) = match self.around {
                Some([around_x, around_z]) => (
                    (x + dx).rem_euclid(around_x as i32),
                    (z + dz).rem_euclid(around_z as i32),
                ),
                None => (x + dx, z + dz),
            };
            self.climate(x, z, &Samples::of(x, z, self.around))
        };
        let along_x = (climate(1, 0) - climate(-1, 0)) / 2.0;
        let along_z = (climate(0, 1) - climate(0, -1)) / 2.0;
        (along_x * along_x + along_z * along_z).sqrt()
    }

    /// How far the column at `x`, `z`, a canonical address on a Planet, lies from the spawn
    /// column, (0, 0): around a Planet, the shorter way along x and along z; in the sandbox,
    /// straight.
    fn distance_from_spawn(&self, x: i32, z: i32) -> f32 {
        let (x, z) = (f64::from(x), f64::from(z));
        let (dx, dz) = match self.around {
            Some([around_x, around_z]) => (x.min(around_x - x), z.min(around_z - z)),
            None => (x, z),
        };
        // A square root is rounded the same on every platform (IEEE 754), as `lap_weights`'
        // are.
        (dx * dx + dz * dz).sqrt() as f32
    }

    /// Whether a cave is carved out at `y` in `column`, `depth` Cells below the surface.
    pub fn is_cave(&self, column: &Column, y: i32, depth: i32) -> bool {
        let threshold = if depth < CAVE_FADE_DEPTH_CELLS {
            // From CAVE_SURFACE_THRESHOLD at the surface down to CAVE_THRESHOLD.
            let nearness = 1.0 - depth as f32 / CAVE_FADE_DEPTH_CELLS as f32;
            CAVE_THRESHOLD + (CAVE_SURFACE_THRESHOLD - CAVE_THRESHOLD) * nearness
        } else {
            CAVE_THRESHOLD
        };
        let y = f64::from(y) * CAVE_FLATTENING;
        column
            .samples
            .sample(|x, z| self.caves.get_noise_3d(x, y, z))
            > threshold
    }

    /// The pocket at `y` in `column`, if Granite there gives way to one.
    pub fn pocket(&self, column: &Column, y: i32) -> Option<Pocket> {
        let y = f64::from(y);
        let samples = column.samples;
        if samples.sample(|x, z| self.pockets.get_noise_3d(x, y, z)) <= POCKET_THRESHOLD {
            return None;
        }
        let kind = samples.sample(|x, z| self.pocket_kinds.get_noise_3d(x, y, z));
        Some(if kind < -POCKET_KIND_SPLIT {
            Pocket::Water
        } else if kind > POCKET_KIND_SPLIT {
            Pocket::Hydrogen
        } else {
            Pocket::CarbonDioxide
        })
    }

    /// The ore at `y` in `column`, if Granite there gives way to one.
    pub fn ore(&self, column: &Column, y: i32) -> Option<Ore> {
        let yf = f64::from(y);
        ORES.iter()
            .zip(&self.ores)
            .find_map(|((ore, heights, threshold), field)| {
                (heights.contains(&y)
                    && column.samples.sample(|x, z| field.get_noise_3d(x, yf, z)) > *threshold)
                    .then_some(*ore)
            })
    }
}

/// Where a column samples each field along x and z, and how much each sample counts. Along y,
/// every field is sampled where the Cell is.
///
/// The sandbox samples its fields at the column itself. A Planet's fields must repeat every lap,
/// so it blends four samples: at the column's canonical address, and a lap back along x, along z,
/// and along both. The sample a lap back counts for nothing at the start of a lap and for
/// everything at its end, which is the start of the next lap ([`lap_weights`]). So the last column
/// before a seam matches the first one past it as any two neighbours match, and so does the
/// column at the corner.
#[derive(Clone, Copy, Debug)]
enum Samples {
    At {
        x: f64,
        z: f64,
    },
    Blended {
        points: [[f64; 2]; 4],
        weights: [f64; 4],
    },
}

impl Samples {
    /// The samples for the column at `x`, `z`, in a world whose fields repeat every `around`
    /// Cells along x and z, if they do. Then `x`, `z` is a canonical address.
    fn of(x: i32, z: i32, around: Option<[f64; 2]>) -> Self {
        let (x, z) = (f64::from(x), f64::from(z));
        let Some([around_x, around_z]) = around else {
            return Samples::At { x, z };
        };
        debug_assert!(
            (0.0..around_x).contains(&x) && (0.0..around_z).contains(&z),
            "the column at ({x}, {z}) lies outside the Planet's canonical addresses"
        );
        let [here_x, back_x] = lap_weights(x / around_x);
        let [here_z, back_z] = lap_weights(z / around_z);
        let (back_x_at, back_z_at) = (x - around_x, z - around_z);
        Samples::Blended {
            points: [
                [x, z],
                [back_x_at, z],
                [x, back_z_at],
                [back_x_at, back_z_at],
            ],
            weights: [
                here_x * here_z,
                back_x * here_z,
                here_x * back_z,
                back_x * back_z,
            ],
        }
    }

    /// The value of `field`, a noise field sampled at `x`, `z`, for this column.
    fn sample(&self, field: impl Fn(f64, f64) -> f32) -> f32 {
        match *self {
            Samples::At { x, z } => field(x, z),
            Samples::Blended { points, weights } => {
                let blended: f64 = points
                    .into_iter()
                    .zip(weights)
                    .map(|([x, z], weight)| weight * f64::from(field(x, z)))
                    .sum();
                // Within -1..=1, as a single sample is, so the surface keeps within its limits and
                // the floor stays hot. Unrelated samples rarely blend past them, but alike ones,
                // as on a Planet only a few Chunks around, could reach up to twice a single
                // sample. No Planet tried so far, down to 1 Chunk around, has.
                blended.clamp(-1.0, 1.0) as f32
            }
        }
    }
}

/// How much a column's own sample counts, and how much the one a lap back does, `share` of the
/// way along a lap: 1 and 0 at its start, moving smoothly to 0 and 1 at its end.
///
/// Their squares add up to 1, so samples far enough apart to be unrelated blend into a field that
/// spreads as widely as each of them. Then caves and pockets, which lie where a field passes a
/// threshold, are as common halfway round the Planet as beside a seam, and hills are as high.
/// Weights that added up to 1 instead would halve the spread halfway round along both x and z,
/// where caves would then fill 0.007 of the ground rather than 0.10, and pockets almost none.
///
/// The weights level off at both ends of a lap, so the slope of a field doesn't change at a
/// seam. Only addition, multiplication and square roots go into them, which give the same result
/// on every platform: a World save relies on that (ADR 0005).
fn lap_weights(share: f64) -> [f64; 2] {
    // Smootherstep, 6s⁵ − 15s⁴ + 10s³: from 0 to 1, close to 10s³ near 0 and 1 − 10(1 − s)³ near
    // 1, so that both square roots level off at the ends.
    let back = share * share * share * (share * (share * 6.0 - 15.0) + 10.0);
    [(1.0 - back).sqrt(), back.sqrt()]
}

/// A thickness from `thinnest` to `thickest` Cells, chosen by `noise`, a field's value from −1 to
/// 1: in equal steps, one per thickness.
fn thickness((thinnest, thickest): (i32, i32), noise: f32) -> i32 {
    let choices = thickest - thinnest + 1;
    // From 0 to 1, then one of `choices` equal steps.
    let share = (noise + 1.0) / 2.0;
    thinnest + ((share * choices as f32) as i32).min(choices - 1)
}

/// The Biome at `climate`, after the border's jitter.
fn biome_at(climate: f32) -> Biome {
    if climate < -CLIMATE_SPLIT {
        Biome::Tundra
    } else if climate > CLIMATE_SPLIT {
        Biome::Desert
    } else {
        Biome::Temperate
    }
}

/// The Atmosphere's and the ground surface's temperature at `climate`: each Biome's own away from
/// the splits, blended smoothly across `blend` either side of each.
///
/// Only arithmetic and square roots go into them, which IEEE 754 rounds the same on every
/// platform: a World save relies on that (ADR 0005).
fn temperatures_k(climate: f32, blend: f32) -> (f32, f32) {
    let lerp =
        |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let step = |edge: f32| smoothstep(edge - blend, edge + blend, climate);
    let tundra_to_temperate = lerp(
        Biome::Tundra.temperatures_k(),
        Biome::Temperate.temperatures_k(),
        step(-CLIMATE_SPLIT),
    );
    lerp(
        tundra_to_temperate,
        Biome::Desert.temperatures_k(),
        step(CLIMATE_SPLIT),
    )
}

/// From 0 at `from` and below to 1 at `to` and above, smoothly: 3t² − 2t³ of the way between.
fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// An OpenSimplex2 noise field at `frequency`, seeded from the world seed and `salt`.
fn noise(seed: u64, salt: u64, frequency: f32) -> FastNoiseLite {
    let mut noise = FastNoiseLite::with_seed(field_seed(seed, salt));
    noise.set_noise_type(Some(NoiseType::OpenSimplex2));
    noise.set_frequency(Some(frequency));
    noise
}

/// The seed of one noise field: the world seed and the field's salt, mixed by SplitMix64's
/// finaliser so that nearby world seeds give unrelated fields.
fn field_seed(seed: u64, salt: u64) -> i32 {
    let mut z = seed.wrapping_add(salt.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    // Keep the low 32 bits.
    z as u32 as i32
}
