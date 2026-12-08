//! The player's body (`docs/plans/35-survival-physiology.md`): breathing at head height, heat
//! exchanged with the Cells it touches, health lost to hazards, and respawning.
//!
//! The body's turn follows each Tick, as the game's simulation thread runs it. Every Tick checks
//! that the Mass of the Cells plus the breath the body holds stays the same.

mod common;

use common::*;
use sim::{
    BodyContact, BodyContacts, BodyTick, Cell, CellPos, Checkpoint, ChunkPos, ChunkSource, Element,
    ElementId, ElementTable, Phase, Physiology, SimSettings, Simulation, Vitals,
};

const GROUND: CellPos = CellPos::new(0, -1, 0);
const FEET: CellPos = CellPos::new(0, 0, 0);
const HEAD: CellPos = CellPos::new(0, 1, 0);

struct Elements {
    table: ElementTable,
    wall: ElementId,
    oxygen: ElementId,
    co2: ElementId,
    hydrogen: ElementId,
    /// A gas that conducts heat as air does, and isn't Oxygen.
    nitrogen: ElementId,
    water: ElementId,
    rock: ElementId,
}

fn elements() -> Elements {
    let mut table = ElementTable::new();
    let wall = table.add(test_wall());
    let oxygen = table.add(test_gas("Oxygen", 1.43));
    let co2 = table.add(test_gas("Carbon Dioxide", 1.98));
    let hydrogen = table.add(test_gas("Hydrogen", 0.09));
    let nitrogen = table.add(test_gas("Nitrogen", 1.25).conductivity(0.024));
    let water = table.add(
        Element::new("Water")
            .phase(Phase::Liquid)
            .density(1_000.0)
            .specific_heat(4.179)
            .conductivity(0.609),
    );
    let rock = table.add(
        Element::new("TestRock")
            .density(2_000.0)
            .specific_heat(1.0)
            .conductivity(2.0),
    );
    Elements {
        table,
        wall,
        oxygen,
        co2,
        hydrogen,
        nitrogen,
        water,
        rock,
    }
}

/// A world of Vacuum with the shipped conduction multiplier, at which heat moves visibly.
fn sim_with(elements: &Elements) -> Simulation {
    let mut sim = Simulation::new(elements.table.clone());
    sim.set_settings(SimSettings {
        conduction_multiplier: 1_000.0,
        ..SimSettings::default()
    })
    .expect("valid settings");
    sim
}

/// The body standing on GROUND, split evenly between the FEET and HEAD Cells.
fn standing() -> BodyContacts {
    BodyContacts {
        head: HEAD,
        immersed: vec![BodyContact::new(FEET, 0.5), BodyContact::new(HEAD, 0.5)],
        support: vec![BodyContact::new(GROUND, 1.0)],
    }
}

/// The Mass of every Cell plus the breath the body holds.
fn accounted_grams(sim: &Simulation, vitals: &Vitals) -> u64 {
    sim.total_mass_grams() + u64::from(vitals.pending_exhale_grams)
}

fn grams_of(sim: &Simulation, cells: &[CellPos], element: ElementId) -> u64 {
    grams_by_element(sim, cells)
        .get(&element)
        .copied()
        .unwrap_or(0)
}

/// One Tick, then the body's turn, as the simulation thread runs them. Checks that the Cells and
/// the held breath together keep their Mass.
fn live(sim: &mut Simulation, vitals: &mut Vitals, contacts: &BodyContacts) -> BodyTick {
    let rules = Physiology::default();
    let before = accounted_grams(sim, vitals);
    sim.tick();
    let outcome = sim.advance_body(vitals, contacts, &rules);
    assert_eq!(
        accounted_grams(sim, vitals),
        before,
        "Cells plus the held breath changed Mass"
    );
    outcome
}

#[test]
fn a_breath_every_ten_ticks_turns_two_grams_of_oxygen_into_carbon_dioxide() {
    let e = elements();
    let mut sim = sim_with(&e);
    let room = SealedBox::build(
        &mut sim,
        e.wall,
        CellPos::new(-1, 0, -1),
        CellPos::new(1, 2, 1),
    );
    for &pos in &room.inside() {
        sim.set(pos, cell(e.oxygen, 1_000, 300.0));
    }
    let cells = room.all();
    let rules = Physiology::default();
    let mut vitals = Vitals::new(&rules);
    assert_eq!(vitals.health, 100);
    assert_eq!(vitals.temperature_k, 310.0);
    let contacts = standing();

    for tick in 1..=9 {
        assert!(!live(&mut sim, &mut vitals, &contacts).breathed);
        assert_eq!(vitals.ticks_without_breath, tick);
    }
    assert!(live(&mut sim, &mut vitals, &contacts).breathed);
    assert_eq!(vitals.ticks_without_breath, 0);
    assert_eq!(
        vitals.pending_exhale_grams, 0,
        "the room had room to exhale"
    );
    assert_eq!(grams_of(&sim, &cells, e.oxygen), 26_998); // 27 Cells × 1,000 g − 2 g.
    assert_eq!(grams_of(&sim, &cells, e.co2), 2);
    assert_eq!(sim.get(HEAD), cell(e.co2, 2, 310.0), "exhaled at body heat");

    // The Carbon Dioxide sinks below the Oxygen, which refills the head Cell for the next breath.
    for _ in 0..9 {
        assert!(!live(&mut sim, &mut vitals, &contacts).breathed);
    }
    assert!(live(&mut sim, &mut vitals, &contacts).breathed);
    assert_eq!(grams_of(&sim, &cells, e.oxygen), 26_996);
    assert_eq!(grams_of(&sim, &cells, e.co2), 4);
    assert_eq!(vitals.health, 100);
}

#[test]
fn a_blocked_exhale_is_held_and_released_once_an_exit_opens() {
    let e = elements();
    let mut sim = sim_with(&e);
    let pocket = SealedBox::build(&mut sim, e.wall, HEAD, HEAD);
    sim.set(HEAD, cell(e.oxygen, 1_000, 300.0));
    let cells = pocket.all();
    let rules = Physiology::default();
    let mut vitals = Vitals::new(&rules);
    let contacts = BodyContacts {
        head: HEAD,
        immersed: vec![BodyContact::new(HEAD, 1.0)],
        support: vec![],
    };

    for _ in 0..10 {
        live(&mut sim, &mut vitals, &contacts);
    }
    // Breathed in, but every neighbour is a wall, so the breath is held.
    assert_eq!(sim.get(HEAD).mass_grams, 998);
    assert_eq!(vitals.pending_exhale_grams, 2);
    assert_eq!(vitals.ticks_without_breath, 0);

    // The next breath falls due at Tick 20, but a breath is still held: no Oxygen is taken.
    for _ in 0..10 {
        assert!(!live(&mut sim, &mut vitals, &contacts).breathed);
    }
    assert_eq!(grams_of(&sim, &cells, e.oxygen), 998);
    assert_eq!(vitals.pending_exhale_grams, 2);
    assert_eq!(vitals.ticks_without_breath, 10);

    // Dig an exit. A dig is an Edit, so the World's Mass is counted again afterwards.
    sim.set(CellPos::new(1, 1, 0), Cell::VACUUM);
    assert!(
        !live(&mut sim, &mut vitals, &contacts).breathed,
        "the head now holds the exhale"
    );
    assert_eq!(vitals.pending_exhale_grams, 0);
    assert_eq!(sim.get(HEAD).element, e.co2);
    let mut cells = cells;
    cells.push(CellPos::new(2, 1, 0));
    // Oxygen was consumed once, and the held breath left exactly once.
    assert_eq!(grams_of(&sim, &cells, e.oxygen), 998);
    assert_eq!(grams_of(&sim, &cells, e.co2), 2);
    for _ in 0..10 {
        live(&mut sim, &mut vitals, &contacts);
    }
    assert_eq!(
        grams_of(&sim, &cells, e.co2),
        2,
        "the breath is never released twice"
    );
}

/// The sealed room of `a_breath_every_ten_ticks_…`, every inside Cell filled with `element` at
/// 1,000 g and body heat.
fn room_of(sim: &mut Simulation, e: &Elements, element: ElementId) -> SealedBox {
    let room = SealedBox::build(sim, e.wall, CellPos::new(-1, 0, -1), CellPos::new(1, 2, 1));
    fill(sim, &room, element);
    room
}

fn fill(sim: &mut Simulation, room: &SealedBox, element: ElementId) {
    for &pos in &room.inside() {
        sim.set(pos, cell(element, 1_000, 310.0));
    }
}

#[test]
fn a_held_breath_waits_outside_oxygen_and_goes_out_once_the_head_is_in_oxygen_again() {
    let e = elements();
    let mut sim = sim_with(&e);
    // Clearing could move this Nitrogen aside for the exhale, but the body holds its breath.
    let room = room_of(&mut sim, &e, e.nitrogen);
    let cells = room.all();
    let rules = Physiology::default();
    let mut vitals = Vitals {
        pending_exhale_grams: 2,
        ..Vitals::new(&rules)
    };
    let contacts = standing();

    for tick in 1..=10 {
        assert!(!live(&mut sim, &mut vitals, &contacts).breathed);
        assert_eq!(vitals.pending_exhale_grams, 2, "Tick {tick}: still held");
    }
    assert_eq!(grams_of(&sim, &cells, e.co2), 0);
    assert_eq!(grams_of(&sim, &cells, e.nitrogen), 27_000); // 27 Cells × 1,000 g.
    assert_eq!(vitals.ticks_without_breath, 10);

    // Refill the room with Oxygen: an Edit, so the World's Mass is counted again afterwards.
    fill(&mut sim, &room, e.oxygen);
    assert!(
        !live(&mut sim, &mut vitals, &contacts).breathed,
        "the head now holds the released breath"
    );
    assert_eq!(vitals.pending_exhale_grams, 0);
    assert_eq!(grams_of(&sim, &cells, e.co2), 2);
    assert_eq!(grams_of(&sim, &cells, e.oxygen), 27_000);

    // The due breath is taken once Oxygen is back at the head.
    let breathed = (0..20).any(|_| live(&mut sim, &mut vitals, &contacts).breathed);
    assert!(breathed, "{vitals:?}");
    assert_eq!(grams_of(&sim, &cells, e.oxygen), 26_998); // 27 × 1,000 g − 2 g.
    assert_eq!(
        grams_of(&sim, &cells, e.co2),
        4,
        "the held breath and this one"
    );
    assert_eq!(vitals.ticks_without_breath, 0);
}

#[test]
fn exhaling_never_happens_outside_oxygen() {
    let e = elements();
    let mut sim = sim_with(&e);
    // Merging the held breath into this Carbon Dioxide would be trivial, but nothing goes out.
    let room = room_of(&mut sim, &e, e.co2);
    let cells = room.all();
    let rules = Physiology::default();
    let mut vitals = Vitals {
        pending_exhale_grams: 2,
        ..Vitals::new(&rules)
    };
    for _ in 0..60 {
        assert!(!live(&mut sim, &mut vitals, &standing()).breathed);
    }
    assert_eq!(grams_of(&sim, &cells, e.co2), 27_000); // 27 Cells × 1,000 g.
    assert_eq!(vitals.pending_exhale_grams, 2);
    assert_eq!(vitals.ticks_without_breath, 60);
    assert_eq!(vitals.health, 90, "Ticks 51 to 60 each cost 1");
}

#[test]
fn less_than_a_breath_of_oxygen_at_the_head_is_holding_breath_too() {
    let e = elements();
    let mut sim = sim_with(&e);
    let room = room_of(&mut sim, &e, e.oxygen);
    // 1 g at the head: less than one 2 g breath, though Oxygen all around could take the exhale.
    sim.set(HEAD, cell(e.oxygen, 1, 310.0));
    let rules = Physiology::default();
    let mut vitals = Vitals {
        ticks_until_breath: 1,
        pending_exhale_grams: 2,
        ..Vitals::new(&rules)
    };
    // The body's turn alone, so no gas moves into the head first.
    assert!(!sim.advance_body(&mut vitals, &standing(), &rules).breathed);
    assert_eq!(vitals.pending_exhale_grams, 2, "nothing went out");
    assert_eq!(sim.get(HEAD), cell(e.oxygen, 1, 310.0), "nothing came in");
    assert_eq!(vitals.ticks_without_breath, 1);

    // 2 g is one breath's worth: the held breath goes out.
    sim.set(HEAD, cell(e.oxygen, 2, 310.0));
    let before = accounted_grams(&sim, &vitals);
    assert!(!sim.advance_body(&mut vitals, &standing(), &rules).breathed);
    assert_eq!(vitals.pending_exhale_grams, 0);
    assert_eq!(accounted_grams(&sim, &vitals), before);
    assert_eq!(grams_of(&sim, &room.all(), e.co2), 2);
}

#[test]
fn water_vacuum_and_other_gases_give_no_oxygen_so_health_falls_after_fifty_ticks() {
    let e = elements();
    // Water at body temperature, so only breathing matters here.
    let heads = [
        cell(e.water, 500_000, 310.0),
        Cell::VACUUM,
        cell(e.co2, 1_000, 310.0),
        cell(e.hydrogen, 1_000, 310.0),
    ];
    for head in heads {
        let mut sim = sim_with(&e);
        SealedBox::build(&mut sim, e.wall, HEAD, HEAD);
        sim.set(HEAD, head);
        let rules = Physiology::default();
        let mut vitals = Vitals::new(&rules);
        let contacts = BodyContacts {
            head: HEAD,
            immersed: vec![BodyContact::new(HEAD, 1.0)],
            support: vec![],
        };
        for tick in 1..=50 {
            assert!(!live(&mut sim, &mut vitals, &contacts).breathed, "{head:?}");
            assert_eq!(vitals.health, 100, "{head:?} at Tick {tick}");
        }
        assert_eq!(
            sim.get(HEAD),
            head,
            "nothing was breathed from the head Cell"
        );
        // From Tick 51, one health per Tick: zero at Tick 150.
        for tick in 51..=149 {
            assert!(!live(&mut sim, &mut vitals, &contacts).died);
            assert_eq!(vitals.health, 150 - tick, "{head:?}");
            assert!(vitals.hazards(&rules).suffocating);
        }
        assert!(live(&mut sim, &mut vitals, &contacts).died);
        assert_eq!(vitals.health, 0);

        vitals.respawn(&rules);
        assert_eq!(vitals, Vitals::new(&rules), "{head:?}");
    }
}

#[test]
fn warm_ground_under_cold_gas_moves_equal_and_opposite_heat() {
    let e = elements();
    let mut sim = sim_with(&e);
    // Small heat capacities, so changes show in f32: 10,000 J/K of rock and 1,250 J/K of gas.
    sim.set(GROUND, cell(e.rock, 10_000, 330.0));
    sim.set(FEET, cell(e.nitrogen, 1_250, 250.0));
    sim.set(HEAD, cell(e.nitrogen, 1_250, 250.0));
    // Without metabolism, the body keeps only what it exchanges.
    let rules = Physiology {
        metabolic_watts: 0.0,
        ..Physiology::default()
    };
    let mut vitals = Vitals::new(&rules);
    // The FEET Cell named in two halves is still one contact.
    let mut contacts = standing();
    contacts.immersed[0].share = 0.25;
    contacts.immersed.push(BodyContact::new(FEET, 0.25));
    let before = [GROUND, FEET, HEAD].map(|pos| sim.get(pos));

    let outcome = sim.advance_body(&mut vitals, &contacts, &rules);

    // The rock gives min(0.5, 2) W/(m·K) × 0.25 m² × 1,000 × 0.2 s × 20 K = 500 J; each gas Cell
    // takes 0.024 × (2 m² × 0.5) × 1,000 × 0.2 s × 60 K = 288 J. The body nets 500 − 576 = −76 J.
    // Both Elements take 1 J/(g·K).
    let joules = |pos: CellPos, before: Cell| {
        let after = sim.get(pos);
        (f64::from(after.temperature_k) - f64::from(before.temperature_k))
            * f64::from(after.mass_grams)
    };
    assert!(
        (joules(GROUND, before[0]) + 500.0).abs() < 0.5,
        "{:?}",
        sim.get(GROUND)
    );
    assert!(
        (joules(FEET, before[1]) - 288.0).abs() < 0.1,
        "{:?}",
        sim.get(FEET)
    );
    assert!(
        (joules(HEAD, before[2]) - 288.0).abs() < 0.1,
        "{:?}",
        sim.get(HEAD)
    );
    assert!((outcome.exchanged_joules + 76.0).abs() < 1e-3);
    // f32 holds 310 K to about 3e-5 K, which is 7.5 J of a 245,000 J/K body.
    let body_joules = f64::from(vitals.temperature_k - 310.0) * 245_000.0;
    assert!((body_joules + 76.0).abs() < 8.0, "{body_joules} J");
    let cells_joules: f64 = [GROUND, FEET, HEAD]
        .into_iter()
        .zip(before)
        .map(|(pos, before)| joules(pos, before))
        .sum();
    assert!(
        (cells_joules + outcome.exchanged_joules).abs() < 0.5,
        "equal and opposite"
    );
}

#[test]
fn exchange_never_carries_a_cell_past_the_body() {
    let e = elements();
    let mut sim = sim_with(&e);
    // A 1 g wisp: uncapped, 0.024 × 2 m² × 1,000 × 0.2 s × 60 K = 576 J would heat it by 576 K.
    sim.set(HEAD, cell(e.nitrogen, 1, 250.0));
    let rules = Physiology {
        metabolic_watts: 0.0,
        ..Physiology::default()
    };
    let mut vitals = Vitals::new(&rules);
    let contacts = BodyContacts {
        head: HEAD,
        immersed: vec![BodyContact::new(HEAD, 1.0)],
        support: vec![],
    };
    sim.advance_body(&mut vitals, &contacts, &rules);
    // The sole contact may move at most what brings the pair level: both end near 309.99976 K.
    let wisp = sim.get(HEAD).temperature_k;
    assert!(
        wisp <= vitals.temperature_k + 1e-4,
        "{wisp} K passed the body"
    );
    assert!((wisp - vitals.temperature_k).abs() < 1e-3);
    assert!(vitals.temperature_k < 310.0);
}

#[test]
fn ordinary_ground_and_air_leave_a_body_safe_and_breathing() {
    let e = elements();
    let mut sim = sim_with(&e);
    let room = SealedBox::build(
        &mut sim,
        e.wall,
        CellPos::new(-2, 0, -2),
        CellPos::new(2, 3, 2),
    );
    for &pos in &room.inside() {
        sim.set(pos, cell(e.oxygen, 1_000, 293.0));
    }
    // The generated surface is 288 K, under an Atmosphere at 293 K.
    sim.set(GROUND, cell(e.rock, 2_000_000, 288.0));
    let rules = Physiology::default();
    let mut vitals = Vitals::new(&rules);
    for _ in 0..1_000 {
        live(&mut sim, &mut vitals, &standing());
        assert_eq!(vitals.hazards(&rules).count(), 0, "{vitals:?}");
    }
    assert_eq!(vitals.health, 100);
    assert!((vitals.temperature_k - 310.0).abs() < 1e-3, "{vitals:?}");
    assert!(
        sim.get(GROUND).temperature_k > 288.0,
        "the ground took body heat"
    );
}

#[test]
fn a_cold_pool_cools_the_body_and_each_hazard_costs_one_health_per_tick() {
    let e = elements();
    let mut sim = sim_with(&e);
    SealedBox::build(&mut sim, e.wall, GROUND, HEAD);
    // Waist-deep in near-freezing Water, head in air that holds no Oxygen.
    sim.set(GROUND, cell(e.rock, 2_000_000, 288.0));
    sim.set(FEET, cell(e.water, 1_000_000, 275.0));
    sim.set(HEAD, cell(e.nitrogen, 1_250, 293.0));
    let rules = Physiology::default();
    // Close to the edge of the safe range, so the cold shows before the lack of breath does.
    let mut vitals = Vitals {
        temperature_k: 308.1,
        ..Vitals::new(&rules)
    };
    let water_before = sim.get(FEET).temperature_k;
    let mut cold_ticks = 0;
    let mut both_ticks = 0;
    for tick in 1.. {
        let (health, temperature) = (vitals.health, vitals.temperature_k);
        let outcome = live(&mut sim, &mut vitals, &standing());
        assert!(
            vitals.temperature_k < temperature,
            "Tick {tick}: the pool must cool the body"
        );
        let hazards = vitals.hazards(&rules);
        assert!(!hazards.too_hot);
        // Health stops at zero.
        assert_eq!(
            health - vitals.health,
            hazards.count().min(health),
            "Tick {tick}"
        );
        cold_ticks += u32::from(hazards.too_cold);
        both_ticks += u32::from(hazards.too_cold && hazards.suffocating);
        if outcome.died {
            break;
        }
        assert!(tick < 1_000, "{vitals:?}");
    }
    assert!(
        cold_ticks > 0 && both_ticks > 0,
        "{cold_ticks} cold, {both_ticks} both"
    );
    assert!(
        sim.get(FEET).temperature_k > water_before,
        "the Water took body heat"
    );
}

/// A world of Vacuum, as `Simulation::new` makes, for restoring checkpoints.
struct VacuumSource;

impl ChunkSource for VacuumSource {
    fn generate(&self, _: ChunkPos) -> Vec<Cell> {
        vec![Cell::VACUUM; sim::CHUNK_SIZE.pow(3)]
    }
}

#[test]
fn restored_cells_and_vitals_carry_on_exactly_as_uninterrupted_ticks() {
    let e = elements();
    let mut sim = sim_with(&e);
    // Warm rock under cold Water, with the head in a pocket of Oxygen: heat moves, and the
    // exhale has nowhere to go, so a breath is held at the capture.
    SealedBox::build(&mut sim, e.wall, GROUND, HEAD);
    sim.set(GROUND, cell(e.rock, 20_000, 320.0));
    sim.set(FEET, cell(e.water, 500_000, 280.0));
    sim.set(HEAD, cell(e.oxygen, 1_000, 285.0));
    let rules = Physiology::default();
    let mut vitals = Vitals::new(&rules);
    let contacts = standing();
    for _ in 0..13 {
        live(&mut sim, &mut vitals, &contacts);
    }
    assert_eq!(vitals.pending_exhale_grams, 2, "the capture holds a breath");
    let captured: (Checkpoint, Vitals) = (sim.checkpoint(), vitals);

    let mut resumed = Simulation::restore(
        e.table.clone(),
        sim.settings().clone(),
        Box::new(VacuumSource),
        captured.0.clone(),
    )
    .expect("the checkpoint restores");
    let mut resumed_vitals = captured.1;
    for run in [(&mut sim, &mut vitals), (&mut resumed, &mut resumed_vitals)] {
        let (sim, vitals) = run;
        for tick in 0..40 {
            if tick == 7 {
                sim.set(CellPos::new(1, 1, 0), Cell::VACUUM); // The same exit in both.
            }
            live(sim, vitals, &contacts);
        }
    }
    assert_eq!(resumed.checkpoint(), sim.checkpoint());
    assert_eq!(resumed_vitals, vitals);
    assert_eq!(
        vitals.pending_exhale_grams, 0,
        "the held breath left after the exit opened"
    );
}

#[test]
fn a_respawn_restores_vitals_but_keeps_a_held_breath_for_one_release() {
    let rules = Physiology::default();
    let mut vitals = Vitals {
        health: 0,
        temperature_k: 300.0,
        ticks_until_breath: 0,
        ticks_without_breath: 140,
        pending_exhale_grams: 2,
    };
    vitals.respawn(&rules);
    assert_eq!(
        vitals,
        Vitals {
            pending_exhale_grams: 2,
            ..Vitals::new(&rules)
        }
    );
    // A dead body does nothing until it respawns.
    let e = elements();
    let mut sim = sim_with(&e);
    sim.set(HEAD, cell(e.oxygen, 1_000, 300.0));
    let mut dead = Vitals {
        health: 0,
        ..vitals
    };
    let held = dead;
    assert!(sim.advance_body(&mut dead, &standing(), &rules).died);
    assert_eq!(dead, held);
    assert_eq!(sim.get(HEAD), cell(e.oxygen, 1_000, 300.0));
}

#[test]
fn a_cell_named_by_both_sides_of_a_seam_is_one_contact() {
    let e = elements();
    let bounds = sim::Bounds::wrapped(8, 8);
    let rules = Physiology {
        metabolic_watts: 0.0,
        ..Physiology::default()
    };
    let exchanged = |contacts: BodyContacts| {
        let mut sim = Simulation::with_bounds(e.table.clone(), Box::new(VacuumSource), bounds);
        sim.set_settings(SimSettings {
            conduction_multiplier: 1_000.0,
            ..SimSettings::default()
        })
        .expect("valid settings");
        sim.set(FEET, cell(e.nitrogen, 1_250, 250.0));
        let mut vitals = Vitals::new(&rules);
        sim.advance_body(&mut vitals, &contacts, &rules);
        (vitals, sim.get(FEET))
    };
    let once = exchanged(BodyContacts {
        head: HEAD,
        immersed: vec![BodyContact::new(FEET, 1.0)],
        support: vec![],
    });
    // 256 Cells is one lap of an 8-Chunk Planet, along x and along z.
    let twice = exchanged(BodyContacts {
        head: HEAD,
        immersed: vec![
            BodyContact::new(CellPos::new(256, 0, 0), 0.5),
            BodyContact::new(CellPos::new(0, 0, -256), 0.5),
        ],
        support: vec![],
    });
    assert_eq!(once, twice);
    assert!(once.1.temperature_k > 250.0);
}

#[test]
fn hot_ground_with_air_to_breathe_kills_by_heat_alone_and_the_body_respawns() {
    let e = elements();
    let mut sim = sim_with(&e);
    let room = SealedBox::build(
        &mut sim,
        e.wall,
        CellPos::new(-2, 0, -2),
        CellPos::new(2, 3, 2),
    );
    for &pos in &room.inside() {
        sim.set(pos, cell(e.oxygen, 1_000, 293.0));
    }
    // The soles take min(0.5, 2) W/(m·K) × 0.25 m² × 290 K ≈ 36 W, more than the 15 W
    // metabolism can shed.
    sim.set(GROUND, cell(e.rock, 2_000_000, 600.0));
    let rules = Physiology::default();
    let mut vitals = Vitals::new(&rules);
    let mut hot_ticks = 0;
    for tick in 1.. {
        let outcome = live(&mut sim, &mut vitals, &standing());
        let hazards = vitals.hazards(&rules);
        assert!(
            !hazards.suffocating && !hazards.too_cold,
            "Tick {tick}: {vitals:?}"
        );
        hot_ticks += u32::from(hazards.too_hot);
        if outcome.died {
            break;
        }
        assert!(tick < 1_000, "{vitals:?}");
    }
    assert_eq!(hot_ticks, 100, "one health per Tick too hot");
    vitals.respawn(&rules);
    assert_eq!(vitals, Vitals::new(&rules));
}
