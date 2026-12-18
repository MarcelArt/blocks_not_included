mod common;

use common::{Invariants, cell, run_ticks};
use sim::{CellPos, Element, ElementError, ElementTable, Phase, SimSettings, Simulation};

const SHIPPED_ELEMENTS: &str = include_str!("../../../assets/elements.ron");

const STARTER_NAMES: [&str; 10] = [
    "Oxygen",
    "Carbon Dioxide",
    "Hydrogen",
    "Steam",
    "Water",
    "Magma",
    "Ice",
    "Granite",
    "Dirt",
    "Igneous Rock",
];

/// One valid Element entry with the given Phase, plus `extra` fields such as Transitions.
fn element(name: &str, phase: &str, extra: &str) -> String {
    format!(
        "(name: {name:?}, phase: {phase}, color: (1.0, 1.0, 1.0), density: 1000.0, \
         specific_heat: 1.0, conductivity: 1.0, {extra})"
    )
}

/// An Elements file listing `entries`.
fn file(entries: &[String]) -> String {
    format!("(elements: [{}])", entries.join(", "))
}

/// Loads `text`, expecting a rejection whose message names `offender`.
fn rejection_naming(offender: &str, text: &str) -> ElementError {
    let error = ElementTable::from_ron(text).expect_err("the file should be rejected");
    let message = error.to_string();
    assert!(
        message.contains(offender),
        "{message:?} doesn't name {offender}"
    );
    error
}

#[test]
fn the_shipped_elements_file_loads_with_all_ten_starter_elements() {
    let elements = ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped file is valid");

    for name in STARTER_NAMES {
        assert!(elements.id_of(name).is_some(), "{name} is missing");
    }
    // The ten starter Elements, the prototype Planet's floor (step 27), appended after them, the
    // fourteen Elements of step 57 after that, and the built-in Vacuum.
    assert_eq!(elements.id_of("Bedrock").map(|id| id.index()), Some(11));
    assert_eq!(elements.iter().count(), 26);
}

/// The Elements step 57 appends, in file order: name, Phase, `low` and `high` thresholds, and
/// Ticks to dig.
type PhaseSixElement = (
    &'static str,
    Phase,
    Option<(f32, &'static str)>,
    Option<(f32, &'static str)>,
    Option<u32>,
);

const PHASE_SIX_ELEMENTS: [PhaseSixElement; 14] = [
    (
        "Grass",
        Phase::Solid,
        None,
        Some((333.15, "Dirt")),
        Some(10),
    ),
    ("Sand", Phase::Solid, None, Some((1500.0, "Magma")), Some(5)),
    (
        "Sandstone",
        Phase::Solid,
        None,
        Some((1500.0, "Magma")),
        Some(15),
    ),
    ("Coal Ore", Phase::Solid, None, None, Some(15)),
    (
        "Copper Ore",
        Phase::Solid,
        None,
        Some((1358.0, "Molten Copper")),
        Some(30),
    ),
    (
        "Iron Ore",
        Phase::Solid,
        None,
        Some((1811.0, "Molten Iron")),
        Some(30),
    ),
    (
        "Gold Ore",
        Phase::Solid,
        None,
        Some((1337.0, "Molten Gold")),
        Some(30),
    ),
    (
        "Molten Copper",
        Phase::Liquid,
        Some((1357.0, "Copper")),
        None,
        None,
    ),
    (
        "Molten Iron",
        Phase::Liquid,
        Some((1810.0, "Iron")),
        None,
        None,
    ),
    (
        "Molten Gold",
        Phase::Liquid,
        Some((1336.0, "Gold")),
        None,
        None,
    ),
    (
        "Copper",
        Phase::Solid,
        None,
        Some((1358.0, "Molten Copper")),
        Some(30),
    ),
    (
        "Iron",
        Phase::Solid,
        None,
        Some((1811.0, "Molten Iron")),
        Some(30),
    ),
    (
        "Gold",
        Phase::Solid,
        None,
        Some((1337.0, "Molten Gold")),
        Some(30),
    ),
    (
        "Perlite",
        Phase::Solid,
        None,
        Some((3000.0, "Magma")),
        Some(100),
    ),
];

#[test]
fn the_shipped_file_holds_the_phase_six_elements() {
    let elements = ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped file is valid");
    let names: Vec<&str> = elements
        .iter()
        .skip(1)
        .map(|(_, element)| element.name.as_str())
        .collect();

    // Saves store a Cell's Element by position, so the eleven older Elements keep theirs and the
    // new ones follow them in order.
    let mut older = STARTER_NAMES.to_vec();
    older.push("Bedrock");
    assert_eq!(names[..11], older[..]);
    let appended: Vec<&str> = PHASE_SIX_ELEMENTS.iter().map(|entry| entry.0).collect();
    assert_eq!(names[11..], appended[..]);

    let threshold = |transition: &Option<sim::Transition>| {
        transition
            .as_ref()
            .map(|t| (t.temperature_k, t.into.clone()))
    };
    let expected = |threshold: Option<(f32, &str)>| threshold.map(|(k, into)| (k, into.to_owned()));
    for (name, phase, low, high, ticks_to_dig) in PHASE_SIX_ELEMENTS {
        let element = elements.get(elements.id_of(name).expect("listed above"));
        assert_eq!(element.phase, phase, "{name}");
        assert_eq!(threshold(&element.low), expected(low), "{name}'s low");
        assert_eq!(threshold(&element.high), expected(high), "{name}'s high");
        assert_eq!(element.ticks_to_dig(), ticks_to_dig, "{name}");
    }
}

#[test]
fn the_older_shipped_solids_keep_their_dig_times() {
    let elements = ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped file is valid");

    for (name, ticks_to_dig) in [
        ("Ice", Some(5)),
        ("Dirt", Some(10)),
        ("Granite", Some(20)),
        ("Igneous Rock", Some(20)),
        ("Bedrock", None),
        ("Water", None),
        ("Oxygen", None),
    ] {
        let element = elements.get(elements.id_of(name).expect("listed"));
        assert_eq!(element.ticks_to_dig(), ticks_to_dig, "{name}");
    }
}

#[test]
fn dig_ticks_is_20_when_left_out() {
    let elements =
        ElementTable::from_ron(&file(&[element("Rock", "Solid", "")])).expect("the file is valid");

    let rock = elements.get(elements.id_of("Rock").expect("Rock is listed"));

    assert_eq!(rock.dig_ticks, 20);
    assert_eq!(rock.ticks_to_dig(), Some(20));
}

#[test]
fn dig_ticks_outside_1_to_1000_is_rejected() {
    for dig_ticks in [0, 1001] {
        let text = file(&[element("Rock", "Solid", &format!("dig_ticks: {dig_ticks}"))]);

        let error = rejection_naming("Rock", &text);

        assert!(
            matches!(
                error,
                ElementError::InvalidProperty {
                    property: "dig_ticks",
                    ..
                }
            ),
            "dig_ticks {dig_ticks}: {error:?}"
        );
        assert!(error.to_string().contains("from 1 to 1000"), "{error}");
    }

    // The builder sets the same field, and both ends of the range are allowed.
    for dig_ticks in [1, 1000] {
        let text = file(&[element("Rock", "Solid", &format!("dig_ticks: {dig_ticks}"))]);
        assert!(
            ElementTable::from_ron(&text).is_ok(),
            "dig_ticks {dig_ticks}"
        );
    }
    let rock = |dig_ticks| {
        let mut elements = ElementTable::new();
        elements.add(
            Element::new("Rock")
                .density(2_700.0)
                .specific_heat(1.0)
                .dig_ticks(dig_ticks),
        );
        elements.validate()
    };
    assert_eq!(rock(1), Ok(()));
    assert_eq!(rock(1000), Ok(()));
    assert!(matches!(
        rock(0),
        Err(ElementError::InvalidProperty {
            property: "dig_ticks",
            ..
        })
    ));
}

#[test]
fn loose_is_false_when_left_out() {
    let text = file(&[
        element("Rock", "Solid", ""),
        element("Gravel", "Solid", "loose: true"),
    ]);
    let elements = ElementTable::from_ron(&text).expect("the file is valid");

    let loose = |name| elements.get(elements.id_of(name).expect("listed")).loose;

    assert!(!loose("Rock"));
    assert!(loose("Gravel"));
    assert!(!Element::new("Rock").loose);
    assert!(Element::new("Gravel").loose(true).loose);
}

#[test]
fn only_a_solid_may_be_loose() {
    for phase in ["Liquid", "Gas"] {
        let text = file(&[element("Slurry", phase, "loose: true")]);

        let error = rejection_naming("Slurry", &text);

        assert_eq!(
            error,
            ElementError::LooseNotSolid {
                element: "Slurry".into()
            },
            "{phase}"
        );
        assert!(error.to_string().contains("only a solid"), "{error}");
    }
}

#[test]
fn sand_is_the_only_loose_shipped_element() {
    let elements = ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped file is valid");

    let loose: Vec<&str> = elements
        .iter()
        .filter(|(_, element)| element.loose)
        .map(|(_, element)| element.name.as_str())
        .collect();

    assert_eq!(loose, ["Sand"]);
}

#[test]
fn only_diggable_solids_have_ticks_to_dig() {
    let granite = Element::new("Granite")
        .density(2_700.0)
        .specific_heat(0.79)
        .dig_ticks(7);
    let tar = Element::new("Tar")
        .phase(Phase::Liquid)
        .density(1_000.0)
        .specific_heat(1.0)
        .dig_ticks(7);
    // A Bedrock that passes the Planet floor's check, which no dig time changes.
    let bedrock = Element::new("Bedrock")
        .density(3_000.0)
        .specific_heat(1.0)
        .dig_ticks(7);
    let mut elements = ElementTable::new();
    elements.add(bedrock.clone());
    assert_eq!(elements.check_bedrock(), Ok(()));

    assert_eq!(granite.ticks_to_dig(), Some(7));
    assert_eq!(tar.ticks_to_dig(), None);
    assert_eq!(bedrock.ticks_to_dig(), None);
}

#[test]
fn a_threshold_may_lead_into_the_same_phase() {
    // Turf withers into the Soil it grows on: solid into solid.
    let same_phase = file(&[
        element(
            "TestTurf",
            "Solid",
            r#"high: Some((temperature_k: 330.0, into: "TestSoil"))"#,
        ),
        element("TestSoil", "Solid", ""),
    ]);
    // Cooling still never melts: a solid's low threshold can't lead into a liquid.
    let melting_on_cooling = file(&[
        element(
            "TestTurf",
            "Solid",
            r#"low: Some((temperature_k: 200.0, into: "TestMud"))"#,
        ),
        element("TestMud", "Liquid", ""),
    ]);

    assert!(
        ElementTable::from_ron(&same_phase).is_ok(),
        "{:?}",
        ElementTable::from_ron(&same_phase)
    );
    let error = rejection_naming("TestTurf", &melting_on_cooling);
    assert!(
        matches!(error, ElementError::WrongDirection { .. }),
        "{error:?}"
    );
    assert!(
        error.to_string().contains("same or a more condensed Phase"),
        "{error}"
    );
}

#[test]
fn water_is_a_liquid_with_a_density_of_1000() {
    let elements = ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped file is valid");

    let water = elements.get(elements.id_of("Water").expect("Water is listed"));

    assert_eq!(water.density, 1000.0);
    assert_eq!(water.phase, Phase::Liquid);
}

#[test]
fn a_transition_into_an_unknown_element_is_rejected() {
    // Steam is not listed.
    let text = file(&[element(
        "Water",
        "Liquid",
        r#"high: Some((temperature_k: 373.15, into: "Steam"))"#,
    )]);

    let error = rejection_naming("Water", &text);

    assert!(
        matches!(error, ElementError::UnknownTarget { .. }),
        "{error:?}"
    );
}

#[test]
fn a_file_that_lists_vacuum_is_rejected() {
    // Vacuum is built in, so the file must not list it, even as a gas.
    let text = file(&[element("Vacuum", "Gas", "")]);

    let error = rejection_naming("Vacuum", &text);

    assert!(matches!(error, ElementError::ReservedName), "{error:?}");
}

#[test]
fn duplicate_names_are_rejected() {
    let text = file(&[
        element("Water", "Liquid", ""),
        element("Water", "Solid", ""),
    ]);

    let error = rejection_naming("Water", &text);

    assert!(
        matches!(error, ElementError::DuplicateName { .. }),
        "{error:?}"
    );
}

#[test]
fn a_missing_hysteresis_gap_is_rejected() {
    // Water at 373.5 K would boil into Steam, which at 373.5 K (< 374 K) condenses straight back.
    let text = file(&[
        element(
            "Water",
            "Liquid",
            r#"high: Some((temperature_k: 373.15, into: "Steam"))"#,
        ),
        element(
            "Steam",
            "Gas",
            r#"low: Some((temperature_k: 374.0, into: "Water"))"#,
        ),
    ]);

    let error = rejection_naming("Water", &text);

    assert!(
        matches!(error, ElementError::NoHysteresisGap { .. }),
        "{error:?}"
    );
}

#[test]
fn a_wrong_direction_transition_is_rejected() {
    // Cooling a liquid must condense it, but this turns Water into a gas.
    let text = file(&[
        element(
            "Water",
            "Liquid",
            r#"low: Some((temperature_k: 272.15, into: "Steam"))"#,
        ),
        element("Steam", "Gas", ""),
    ]);

    let error = rejection_naming("Water", &text);

    assert!(
        matches!(error, ElementError::WrongDirection { .. }),
        "{error:?}"
    );
}

#[test]
fn an_element_with_zero_density_or_zero_specific_heat_is_rejected() {
    let zero_density = r#"(elements: [(name: "Ghost", phase: Gas, color: (1.0, 1.0, 1.0),
        density: 0.0, specific_heat: 1.0, conductivity: 1.0)])"#;
    let zero_specific_heat = r#"(elements: [(name: "Ghost", phase: Gas, color: (1.0, 1.0, 1.0),
        density: 1.0, specific_heat: 0.0, conductivity: 1.0)])"#;

    for text in [zero_density, zero_specific_heat] {
        let error = rejection_naming("Ghost", text);

        assert!(
            matches!(error, ElementError::InvalidProperty { .. }),
            "{error:?}"
        );
    }
}

#[test]
fn an_empty_name_is_rejected() {
    let text = file(&[element("Water", "Liquid", ""), element("", "Solid", "")]);

    // The nameless Element is the second one listed.
    let error = rejection_naming("#2", &text);

    assert!(matches!(error, ElementError::EmptyName { .. }), "{error:?}");
}

#[test]
fn a_low_threshold_that_is_not_below_the_high_threshold_is_rejected() {
    // At 375 K this Water would be both above its boiling point and below its freezing point.
    let text = file(&[
        element(
            "Water",
            "Liquid",
            r#"low: Some((temperature_k: 380.0, into: "Ice")),
               high: Some((temperature_k: 373.15, into: "Steam"))"#,
        ),
        element("Ice", "Solid", ""),
        element("Steam", "Gas", ""),
    ]);

    let error = rejection_naming("Water", &text);

    assert!(
        matches!(error, ElementError::LowNotBelowHigh { .. }),
        "{error:?}"
    );
}

#[test]
fn a_listed_element_in_the_vacuum_phase_is_rejected() {
    // The built-in Vacuum is the only Element in the vacuum Phase.
    let text = file(&[element("Void", "Vacuum", "")]);

    let error = rejection_naming("Void", &text);

    assert!(
        matches!(error, ElementError::VacuumPhase { .. }),
        "{error:?}"
    );
}

#[test]
fn a_transition_into_vacuum_is_rejected() {
    // A Transition keeps the Cell's Mass, but a Vacuum Cell must hold none.
    let text = file(&[element(
        "Hydrogen",
        "Gas",
        r#"high: Some((temperature_k: 5000.0, into: "Vacuum"))"#,
    )]);

    let error = rejection_naming("Hydrogen", &text);

    assert!(
        matches!(error, ElementError::WrongDirection { .. }),
        "{error:?}"
    );
}

#[test]
fn a_tint_outside_0_to_1_is_rejected() {
    for tint in ["-0.1", "1.5", "NaN"] {
        let text = file(&[element("Fog", "Gas", &format!("tint: {tint}"))]);

        let error = rejection_naming("Fog", &text);

        assert!(
            matches!(
                error,
                ElementError::InvalidProperty {
                    property: "tint",
                    ..
                }
            ),
            "tint {tint}: {error:?}"
        );
    }

    // The builder sets the same field, and both ends of the range are allowed.
    let fog = |tint| {
        let mut elements = ElementTable::new();
        elements.add(
            Element::new("Fog")
                .phase(Phase::Gas)
                .density(1.0)
                .specific_heat(1.0)
                .tint(tint),
        );
        elements.validate()
    };
    assert_eq!(fog(0.0), Ok(()));
    assert_eq!(fog(1.0), Ok(()));
    assert!(matches!(
        fog(1.01),
        Err(ElementError::InvalidProperty {
            property: "tint",
            ..
        })
    ));
}

#[test]
fn every_fluid_is_tinted_in_the_shipped_file() {
    let elements = ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped file is valid");

    // Each gas's opacity per metre at two atmospheres (step 50), and each liquid's to an eye
    // beneath its surface (step 52). Solids are 0. Step 53 lowered Oxygen from 0.005, whose view
    // fog outdoors read as a fog bank; step 55 raised it to 0.04, Hydrogen's, since where Oxygen
    // is the Atmosphere the game draws its haze by a setting of its own, not by this tint.
    for (_, element) in elements.iter() {
        let expected = match element.name.as_str() {
            "Oxygen" => 0.04,
            "Hydrogen" => 0.04,
            "Carbon Dioxide" => 0.12,
            "Steam" => 0.25,
            "Water" => 0.15,
            "Magma" => 0.9,
            // Nearly opaque, like Magma (step 57).
            "Molten Copper" | "Molten Iron" | "Molten Gold" => 0.95,
            _ => 0.0,
        };
        if matches!(element.phase, Phase::Gas | Phase::Liquid) {
            assert!(
                expected > 0.0,
                "{} is a fluid the test doesn't know",
                element.name
            );
        }
        assert_eq!(element.tint, expected, "{}", element.name);
    }
}

#[test]
fn a_viscosity_outside_1_to_100_is_rejected() {
    for viscosity in ["0.5", "101", "NaN"] {
        let text = file(&[element("Tar", "Liquid", &format!("viscosity: {viscosity}"))]);

        let error = rejection_naming("Tar", &text);

        assert!(
            matches!(
                error,
                ElementError::InvalidProperty {
                    property: "viscosity",
                    ..
                }
            ),
            "viscosity {viscosity}: {error:?}"
        );
    }

    // The builder sets the same field, and both ends of the range are allowed.
    let tar = |viscosity| {
        let mut elements = ElementTable::new();
        elements.add(
            Element::new("Tar")
                .phase(Phase::Liquid)
                .density(1_000.0)
                .specific_heat(1.0)
                .viscosity(viscosity),
        );
        elements.validate()
    };
    assert_eq!(tar(1.0), Ok(()));
    assert_eq!(tar(100.0), Ok(()));
    assert!(matches!(
        tar(0.99),
        Err(ElementError::InvalidProperty {
            property: "viscosity",
            ..
        })
    ));
}

#[test]
fn viscosity_is_1_when_left_out() {
    let elements =
        ElementTable::from_ron(&file(&[element("Tar", "Liquid", "")])).expect("the file is valid");

    let tar = elements.get(elements.id_of("Tar").expect("Tar is listed"));

    assert_eq!(tar.viscosity, 1.0);
}

#[test]
fn shipped_viscosities() {
    let elements = ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped file is valid");

    for (_, element) in elements.iter() {
        let expected = match element.name.as_str() {
            "Magma" => 10.0,
            "Molten Iron" => 5.0,
            "Molten Copper" | "Molten Gold" => 3.0,
            _ => 1.0,
        };
        assert_eq!(element.viscosity, expected, "{}", element.name);
    }
}

#[test]
fn a_table_written_as_an_elements_file_reads_back_identical() {
    let shipped = ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped file is valid");
    // The shipped Elements, then one with a Density whose shortest decimal form needs all nine
    // digits, a tint, a Viscosity, a dig time, and both Transitions, and a Loose solid, so every
    // field is written.
    let mut table = ElementTable::new();
    for (_, element) in shipped.iter().skip(1) {
        table.add(element.clone());
    }
    let awkward_density = f32::from_bits(0x4479_8001); // 998.000061…
    table.add(
        Element::new("Brine")
            .phase(Phase::Liquid)
            .density(awkward_density)
            .specific_heat(3.9)
            .conductivity(0.6)
            .tint(0.3)
            .viscosity(3.5)
            .dig_ticks(12)
            .low(252.15, "Ice")
            .high(380.15, "Steam"),
    );
    table.add(
        Element::new("Gravel")
            .density(1_800.0)
            .specific_heat(0.84)
            .conductivity(0.4)
            .loose(true),
    );

    let read = ElementTable::from_ron(&table.to_ron()).expect("the written table is valid");

    assert_eq!(read, table);
    let gravel = read.get(read.id_of("Gravel").expect("Gravel is listed"));
    assert!(gravel.loose);
    let brine = read.get(read.id_of("Brine").expect("Brine is listed"));
    assert_eq!(brine.density.to_bits(), awkward_density.to_bits());
}

#[test]
fn settings_written_as_ron_read_back_identical() {
    let settings = SimSettings {
        conduction_multiplier: 1_000.0,
        // The f64 just above 0.1, whose shortest decimal form needs 17 digits.
        gas_evening_out_fraction: f64::from_bits(0.1f64.to_bits() + 1),
        settled_chunks_enabled: false,
        active_region_chunks: [6, 3, 5],
        ..SimSettings::default()
    };

    let text = ron::to_string(&settings).expect("settings serialise");
    let read: SimSettings = ron::from_str(&text).expect("the written settings parse");

    assert_eq!(read, settings);
}

#[test]
fn an_element_id_is_found_by_its_index_only_within_its_table() {
    let elements = ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped file is valid");

    for (id, _) in elements.iter() {
        assert_eq!(elements.id_at(id.index()), Some(id));
    }
    // Vacuum, the ten starter Elements, Bedrock and the fourteen of step 57 take indices 0 to 25.
    assert_eq!(
        elements.id_at(25).map(|id| elements.get(id).name.as_str()),
        Some("Perlite")
    );
    assert_eq!(elements.id_at(26), None);
    assert_eq!(elements.id_at(u16::MAX), None);
}

/// A solid that conducts heat at `conductivity`, with 1 J/(g·K) so a Cell's heat capacity is its
/// Mass in grams.
fn rock(name: &str, conductivity: f32) -> Element {
    Element::new(name)
        .density(2_700.0)
        .specific_heat(1.0)
        .conductivity(conductivity)
}

/// Rock, Sand and Clay, in that order. Rock conducts at `rock_conductivity`, and the other two
/// conduct no heat.
fn three_rocks(rock_conductivity: f32) -> ElementTable {
    let mut elements = ElementTable::new();
    elements.add(rock("Rock", rock_conductivity));
    elements.add(rock("Sand", 0.0));
    elements.add(rock("Clay", 0.0));
    elements
}

/// A hot and a cold Rock Cell side by side, with Rock conducting no heat, after one Tick: nothing
/// has changed, so their Chunk is Settled.
struct SettledPair {
    sim: Simulation,
    hot: CellPos,
    cold: CellPos,
    invariants: Invariants,
}

impl SettledPair {
    fn new() -> Self {
        let elements = three_rocks(0.0);
        let rock = elements.id_of("Rock").expect("Rock is listed");
        let mut sim = Simulation::new(elements);
        let (hot, cold) = (CellPos::new(0, 0, 0), CellPos::new(1, 0, 0));
        sim.set(hot, cell(rock, 1_000, 400.0));
        sim.set(cold, cell(rock, 1_000, 300.0));
        let invariants = Invariants::record(&sim, vec![hot, cold]);

        run_ticks(&mut sim, 1, &invariants);

        assert_eq!(
            sim.stats().settled_chunks,
            1,
            "the pair's Chunk should be Settled"
        );
        Self {
            sim,
            hot,
            cold,
            invariants,
        }
    }

    fn temperatures(&self) -> [f32; 2] {
        [
            self.sim.get(self.hot).temperature_k,
            self.sim.get(self.cold).temperature_k,
        ]
    }
}

#[test]
fn replaced_elements_with_changed_properties_take_effect_on_the_next_tick() {
    let mut pair = SettledPair::new();

    let replaced = pair.sim.replace_elements(three_rocks(100.0));
    run_ticks(&mut pair.sim, 1, &pair.invariants);

    assert_eq!(replaced, Ok(()));
    // Rock now conducts, and replacing the table woke the Settled Chunk, so heat has flowed.
    let [hot, cold] = pair.temperatures();
    assert!(hot < 400.0 && cold > 300.0, "{hot} K and {cold} K");
}

#[test]
fn an_element_appended_at_the_end_is_accepted_and_cells_can_hold_it() {
    let mut pair = SettledPair::new();
    let mut elements = three_rocks(0.0);
    let silt = elements.add(rock("Silt", 100.0));

    let replaced = pair.sim.replace_elements(elements);
    let (warm, cool) = (CellPos::new(0, 2, 0), CellPos::new(1, 2, 0));
    pair.sim.set(warm, cell(silt, 1_000, 350.0));
    pair.sim.set(cool, cell(silt, 1_000, 250.0));
    let invariants = Invariants::record(&pair.sim, vec![pair.hot, pair.cold, warm, cool]);
    run_ticks(&mut pair.sim, 1, &invariants);

    assert_eq!(replaced, Ok(()));
    let [warm, cool] = [warm, cool].map(|pos| pair.sim.get(pos).temperature_k);
    assert!(
        warm < 350.0 && cool > 250.0,
        "Silt conducts: {warm} K and {cool} K"
    );
    // Rock still conducts no heat.
    assert_eq!(pair.temperatures(), [400.0, 300.0]);
}

#[test]
fn a_reordered_renamed_or_removed_element_is_rejected_and_the_old_table_stays() {
    // Each candidate also makes Rock conduct, which would show if it were taken up.
    let table = |names: &[&str]| {
        let mut elements = ElementTable::new();
        for &name in names {
            elements.add(rock(name, if name == "Rock" { 100.0 } else { 0.0 }));
        }
        elements
    };
    let missing_sand = || ElementError::MissingElement {
        element: "Sand".into(),
    };
    let candidates = [
        (
            "reordered",
            table(&["Sand", "Rock", "Clay"]),
            // Rock was #1 and is now #2.
            ElementError::ElementMoved {
                element: "Rock".into(),
                from: 1,
                to: 2,
            },
            "Rock",
        ),
        (
            "renamed",
            table(&["Rock", "Silt", "Clay"]),
            missing_sand(),
            "Sand",
        ),
        ("removed", table(&["Rock", "Clay"]), missing_sand(), "Sand"),
    ];

    for (change, elements, expected, offender) in candidates {
        let mut pair = SettledPair::new();

        let replaced = pair.sim.replace_elements(elements);
        run_ticks(&mut pair.sim, 1, &pair.invariants);

        let error = replaced.expect_err(change);
        assert_eq!(error, expected, "{change}");
        let message = error.to_string();
        assert!(
            message.contains(offender),
            "{change}: {message:?} doesn't name {offender}"
        );
        // Rock still conducts no heat.
        assert_eq!(pair.temperatures(), [400.0, 300.0], "{change}");
    }
}
