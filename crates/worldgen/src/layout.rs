//! The layout of the Sim Sandbox's world and of a Planet's: where the surface lies, and what fills
//! the world above and below it. The values come from the design session
//! (`docs/plans/07-world-generation.md`). A Planet samples the same fields, blended so that they
//! repeat every lap along x and z ([`Samples`]).

use std::ops::RangeInclusive;

use fastnoise_lite::{FastNoiseLite, FractalType, NoiseType};
use sim::{Bounds, CHUNK_SIZE};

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

/// The temperature of the Atmosphere.
pub(crate) const ATMOSPHERE_TEMPERATURE_K: f32 = 293.0;

/// The temperature of the ground at the surface, from which it rises with depth.
const SURFACE_TEMPERATURE_K: f32 = 288.0;

/// How much warmer the ground gets per Cell of depth below the surface: about 288 K at the
/// surface, and at most 288 + 2 × 156 = 600 K just above the shell under the highest hills, 40
/// Cells above y = 0 and 116 above the shell's top. Water pockets deeper than
/// (373.15 − 288) / 2 ≈ 43 Cells come out as Steam.
const TEMPERATURE_GRADIENT_K_PER_CELL: f32 = 2.0;

/// The surface rolls around y = 0 by at most this many Cells up or down.
const SURFACE_AMPLITUDE_CELLS: f32 = 40.0;
/// Hills are a few hundred Cells across.
const SURFACE_FREQUENCY: f32 = 1.0 / 256.0;
const SURFACE_OCTAVES: i32 = 3;

/// The Dirt layer on top of the ground is this many Cells thick, at least and at most.
const DIRT_DEPTH_CELLS: (i32, i32) = (3, 5);
const DIRT_DEPTH_FREQUENCY: f32 = 1.0 / 32.0;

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
    /// How many Cells of Dirt lie on top of the Granite, from the surface down.
    pub dirt_depth: i32,
    /// Whether the column lies in a gap in the Perlite shell, where the ground above meets the
    /// Magma band.
    pub shell_gap: bool,
    /// Where the column samples each field.
    samples: Samples,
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
        let (thinnest, thickest) = DIRT_DEPTH_CELLS;
        let choices = thickest - thinnest + 1;
        // From 0 to 1, then one of `choices` equal steps.
        let share = (samples.sample(|x, z| self.dirt_depth.get_noise_2d(x, z)) + 1.0) / 2.0;
        let dirt_depth = thinnest + ((share * choices as f32) as i32).min(choices - 1);
        let shell_gap =
            samples.sample(|x, z| self.shell_gaps.get_noise_2d(x, z)) > SHELL_GAP_THRESHOLD;
        Column {
            surface_y,
            dirt_depth,
            shell_gap,
            samples,
        }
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

/// The temperature of the ground `depth` Cells below the surface.
pub(crate) fn ground_temperature(depth: i32) -> f32 {
    SURFACE_TEMPERATURE_K + TEMPERATURE_GRADIENT_K_PER_CELL * depth as f32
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
