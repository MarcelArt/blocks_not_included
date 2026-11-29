//! Times world generation, in the sandbox and on the first Planet. Run it in a release build:
//!
//! ```text
//! cargo run --release -p worldgen --example generation_timings
//! ```

use std::time::{Duration, Instant};

use sim::{Bounds, CellPos, ChunkPos, ChunkSource, ElementTable, Simulation};
use worldgen::{FIRST_PLANET_BOUNDS, Generator};

const SEED: u64 = 2026;
const CHUNK_RUNS: u32 = 50;
const REGION_RUNS: u32 = 5;
const SPAWN_RUNS: u32 = 3;

/// The game's render distance around the focus's Chunk (`RENDER_DISTANCE` in
/// `src/sim_bridge.rs`): 6 Chunks along x and z, and 3 along y.
const RENDER_HORIZONTAL: i32 = 6;
const RENDER_VERTICAL: i32 = 3;

fn main() {
    let elements = ElementTable::from_ron(include_str!("../../../assets/elements.ron"))
        .expect("the shipped Elements file is valid");
    for (world, bounds) in [
        ("Sandbox", Bounds::INFINITE),
        ("First Planet", FIRST_PLANET_BOUNDS),
    ] {
        println!("{world}:");
        time_world(&elements, bounds);
    }
}

fn time_world(elements: &ElementTable, bounds: Bounds) {
    let generator = || Generator::with_bounds(SEED, elements, bounds).expect("enough Elements");
    let bottom_layer = *bounds.chunk_layers().start();

    println!("  One Chunk, mean of {CHUNK_RUNS} runs:");
    let one = generator();
    for (label, chunk) in [
        ("sky (all Atmosphere)", ChunkPos::new(0, 4, 0)),
        ("surface", ChunkPos::new(0, 0, 0)),
        ("underground", ChunkPos::new(0, -10, 0)),
        ("floor", ChunkPos::new(0, bottom_layer, 0)),
    ] {
        let mean = mean_of(CHUNK_RUNS, || {
            std::hint::black_box(one.generate(chunk));
        });
        println!("    {label:<26} {:>8.2} ms", millis(mean));
    }

    println!("  A full Active Region (4 × 2 × 4 Chunks), mean of {REGION_RUNS} runs:");
    // `with_bounds` generates the Active Region around the origin, across the surface.
    let mean = mean_of_with_setup(
        REGION_RUNS,
        || (elements.clone(), generator()),
        |(elements, generator)| {
            std::hint::black_box(Simulation::with_bounds(
                elements,
                Box::new(generator),
                bounds,
            ));
        },
    );
    println!("    {:<26} {:>8.2} ms", "around the surface", millis(mean));
    // Moving the focus far down generates a whole new Active Region underground.
    let mean = mean_of_with_setup(
        REGION_RUNS,
        || Simulation::with_bounds(elements.clone(), Box::new(generator()), bounds),
        |mut sim| {
            sim.focus_on(CellPos::new(0, -500, 0));
            std::hint::black_box(sim);
        },
    );
    println!("    {:<26} {:>8.2} ms", "underground", millis(mean));

    println!(
        "  Around a new player at the origin, as a New World loads it, mean of {SPAWN_RUNS} runs:"
    );
    let mut spawn = Duration::ZERO;
    let mut region = Duration::ZERO;
    let mut view = Duration::ZERO;
    let mut view_chunks = 0;
    for _ in 0..SPAWN_RUNS {
        let source = generator();
        // The spawn search: the origin's column from the top down, to the first ground.
        let start = Instant::now();
        let feet = just_above_surface(&source, elements, bounds);
        spawn += start.elapsed();
        // The Active Region around the feet.
        let start = Instant::now();
        let mut sim = Simulation::with_bounds(elements.clone(), Box::new(source), bounds);
        sim.focus_on(feet);
        region += start.elapsed();
        // Render distance around the feet's Chunk, one Chunk after another, as the simulation
        // thread loads it. Chunks of the Active Region are loaded already.
        let centre = ChunkPos::of(feet);
        let layers = bounds.chunk_layers();
        let chunks: Vec<ChunkPos> = (centre.y - RENDER_VERTICAL..=centre.y + RENDER_VERTICAL)
            .filter(|y| layers.contains(y))
            .flat_map(|y| {
                (-RENDER_HORIZONTAL..=RENDER_HORIZONTAL).flat_map(move |dz| {
                    (-RENDER_HORIZONTAL..=RENDER_HORIZONTAL)
                        .map(move |dx| ChunkPos::new(centre.x + dx, y, centre.z + dz))
                })
            })
            .collect();
        view_chunks = chunks.len();
        let start = Instant::now();
        for chunk in chunks {
            sim.load(chunk);
        }
        view += start.elapsed();
        std::hint::black_box(sim);
    }
    for (label, total) in [
        ("spawn search", spawn),
        ("Active Region", region),
        (
            &format!("render distance ({view_chunks} Chunks)") as &str,
            view,
        ),
    ] {
        println!("    {label:<26} {:>8.2} ms", millis(total / SPAWN_RUNS));
    }
}

/// Just above the highest ground at the origin: the spawn search the game makes for a new World
/// (`just_above_surface` in `src/sim_bridge.rs`).
fn just_above_surface(source: &Generator, elements: &ElementTable, bounds: Bounds) -> CellPos {
    for chunk_y in bounds.chunk_layers().rev() {
        let chunk = ChunkPos::new(0, chunk_y, 0);
        let cells = source.generate(chunk);
        let size = sim::CHUNK_SIZE as i32;
        for y in (0..size).rev() {
            // The origin's column is the first in each layer of the Chunk.
            let cell = cells[(y * size * size) as usize];
            if matches!(
                elements.get(cell.element).phase,
                sim::Phase::Solid | sim::Phase::Liquid
            ) {
                return CellPos::new(0, chunk_y * size + y + 1, 0);
            }
        }
    }
    CellPos::new(0, 0, 0)
}

fn mean_of(runs: u32, mut work: impl FnMut()) -> Duration {
    mean_of_with_setup(runs, || (), |()| work())
}

/// The mean time `work` takes, each run on a fresh value from `setup`, which isn't timed.
fn mean_of_with_setup<T>(
    runs: u32,
    mut setup: impl FnMut() -> T,
    mut work: impl FnMut(T),
) -> Duration {
    let mut total = Duration::ZERO;
    for _ in 0..runs {
        let input = setup();
        let start = Instant::now();
        work(input);
        total += start.elapsed();
    }
    total / runs
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}
