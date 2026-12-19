//! How long a Sandbox Edit takes from [`SimBridge::send`] to [`WorldView`], in the World of seed
//! 42 with the shipped Elements and settings, as `cargo run` opens it.
//!
//! The simulation handles commands between Ticks, so an Edit sent during a Tick waits for it.
//! This measures that wait once render distance has loaded. It depends on the machine and on
//! what else runs, so it is ignored by default:
//!
//! ```text
//! cargo test --test edit_latency -- --ignored --nocapture
//! ```
//!
//! In the game, Bevy's own threads compete with the simulation's, and a Tick takes about twice
//! as long as here. `EDIT_LATENCY_BUSY_THREADS=5` spins that many threads alongside, which comes
//! close to that on an 8-thread machine.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use blocks_not_included::saves::GameMode;
use blocks_not_included::session::{OpenWorld, SessionPlugin, WorldStart};
use blocks_not_included::sim_bridge::{
    SimBridge, SimBridgePlugin, SimCommand, SimFocus, SimReport,
};
use blocks_not_included::world::WorldView;
use sim::{Cell, CellPos, Edit, ElementTable, SimSettings};

/// How many Edits are timed.
const SAMPLES: usize = 40;

/// The longest any one wait may take before the measurement gives up.
const TIMEOUT: Duration = Duration::from_secs(10);

fn shipped_elements() -> ElementTable {
    ElementTable::from_ron(include_str!("../assets/elements.ron"))
        .expect("the shipped Elements are valid")
}

/// An app with the seed-42 Sandbox World open, as a new game opens it.
fn app() -> App {
    let settings: SimSettings = ron::from_str(include_str!("../assets/sim_settings.ron"))
        .expect("the shipped settings file parses");
    let (start, _) = WorldStart::new_game(GameMode::Sandbox, 42, shipped_elements(), settings)
        .expect("the shipped Elements are enough");
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, SessionPlugin, SimBridgePlugin));
    app.world_mut().commands().queue(OpenWorld(start));
    app.world_mut().flush();
    app.update();
    app
}

/// Runs frames, about two a millisecond, until `done` holds.
fn update_until(app: &mut App, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !done(app) {
        assert!(start.elapsed() < TIMEOUT, "timed out");
        thread::sleep(Duration::from_micros(500));
        app.update();
    }
}

/// Runs frames until render distance has loaded: [`WorldView`] stops growing for 2 s.
fn wait_for_render_distance(app: &mut App) {
    let (mut len, mut grew_at) = (0, Instant::now());
    while grew_at.elapsed() < Duration::from_secs(2) {
        app.update();
        let now = app.world().resource::<WorldView>().len();
        if now != len {
            (len, grew_at) = (now, Instant::now());
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// Spins `EDIT_LATENCY_BUSY_THREADS` threads, if set, until the returned flag is raised.
fn busy_threads() -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let count: usize = std::env::var("EDIT_LATENCY_BUSY_THREADS")
        .ok()
        .and_then(|count| count.parse().ok())
        .unwrap_or(0);
    for _ in 0..count {
        let stop = Arc::clone(&stop);
        thread::spawn(move || {
            let mut x = 0_u64;
            while !stop.load(Ordering::Relaxed) {
                x = std::hint::black_box(x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1));
            }
        });
    }
    stop
}

fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * fraction).round() as usize]
}

#[test]
#[ignore = "timing: run on its own with --ignored --nocapture"]
fn an_edit_reaches_the_world_view_well_within_a_tick() {
    let busy = busy_threads();
    let mut app = app();
    wait_for_render_distance(&mut app);
    let granite = shipped_elements().id_of("Granite").expect("Granite ships");
    let focus = app.world().resource::<SimFocus>().0;

    // A fixed xorshift sequence of waits, so the Edits land all over the Tick's 200 ms.
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    let mut latencies_ms = Vec::with_capacity(SAMPLES);
    for i in 0..SAMPLES {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let until = Instant::now() + Duration::from_millis(seed % 200);
        update_until(&mut app, |_| Instant::now() >= until);

        // Columns beside the focus, a few Cells up, inside the Active Region: Granite is placed
        // into the air, then dug out again the next time round.
        let pos = CellPos::new(focus.x + (i as i32 % 7) - 3, focus.y + 3, focus.z + 4);
        let is_granite = |app: &App| {
            let view = app.world().resource::<WorldView>();
            view.cell(pos).map(|cell| cell.element == granite)
        };
        let place = is_granite(&app) != Some(true);
        let edit = if place {
            let cell = Cell {
                element: granite,
                mass_grams: 1_000_000,
                temperature_k: 290.0,
            };
            Edit::Place { pos, cell }
        } else {
            Edit::Dig { pos }
        };
        let sent = Instant::now();
        app.world()
            .resource::<SimBridge>()
            .send(SimCommand::Edit(edit));
        update_until(&mut app, |app| is_granite(app) == Some(place));
        latencies_ms.push(sent.elapsed().as_secs_f64() * 1_000.0);
    }
    busy.store(true, Ordering::Relaxed);

    latencies_ms.sort_by(f64::total_cmp);
    let report = app.world().resource::<SimReport>();
    let median = percentile(&latencies_ms, 0.5);
    println!(
        "send→view over {SAMPLES} Edits: median {median:.1} ms, 90th percentile {:.1} ms, \
         max {:.1} ms; latest Tick took {:.1} ms with {} active Chunks",
        percentile(&latencies_ms, 0.9),
        latencies_ms[SAMPLES - 1],
        report.tick_duration.as_secs_f64() * 1_000.0,
        report.stats.active_chunks,
    );
    assert!(median < 30.0, "median {median:.1} ms");
}
