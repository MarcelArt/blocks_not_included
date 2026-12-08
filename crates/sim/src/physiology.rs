//! The player's body in Survival (`docs/plans/35-survival-physiology.md`): breathing at head
//! height, exchanging heat with the Cells it touches, and the health it loses to Oxygen
//! deprivation and an unsafe body temperature.
//!
//! The game says which Cells the body touches ([`BodyContacts`]). Once per Tick, after the Tick,
//! [`Simulation::advance_body`] resolves them against the simulation's own Cells, in this order:
//! heat exchange, metabolism, breathing, then health.
//!
//! # Breathing
//!
//! The body breathes in and out only while its head Cell holds at least one breath of Oxygen.
//! Anywhere else (Water, Vacuum, any other gas) it holds its breath: nothing goes in or out, and
//! the time since its last breath keeps counting towards suffocation.
//!
//! # Mass
//!
//! A breath takes Oxygen out of the head Cell and holds the same Mass as a pending exhale until
//! that much Carbon Dioxide is released at head height (`player_displacement.rs`). A held breath
//! goes out the next time the head is in Oxygen, before the next breath in. The Mass of every
//! Cell plus [`Vitals::pending_exhale_grams`] never changes.
//!
//! # Heat
//!
//! Each contact exchanges heat with the body as two Cells do across a face (`heat.rs`): the
//! poorer conductor limits it and the conduction multiplier speeds it up. Each contact's flow is
//! capped at its share of what would bring that pair level, so neither the body nor a Cell ever
//! overshoots. The Cells lose exactly what the body gains.
//!
//! Metabolism then returns the body towards its starting temperature, with at most
//! [`Physiology::metabolic_watts`]. It is sped up by the conduction multiplier just as conduction
//! is, so whether a place is safe doesn't depend on the multiplier, only how quickly it shows.
//! Metabolic heat comes from the body, not from any Cell.

use crate::cell::{Cell, CellPos};
use crate::chunk::locate;
use crate::element::{ElementId, Phase};
use crate::simulation::{Simulation, TICK_SECONDS};

/// Tuning for the player's body. The defaults are the suggested initial values.
#[derive(Clone, Debug, PartialEq)]
pub struct Physiology {
    /// Ticks from one breath to the next.
    pub breath_interval_ticks: u32,
    /// Grams of Oxygen one breath takes. It exhales the same Mass of Carbon Dioxide.
    pub breath_grams: u32,
    /// Ticks without a successful breath before health falls.
    pub breath_hold_ticks: u32,
    /// Health at the start, and after a respawn.
    pub max_health: u32,
    /// Body temperature at the start and after a respawn, and the one metabolism returns to.
    pub start_temperature_k: f32,
    /// Below this, the body is too cold.
    pub safe_min_k: f32,
    /// Above this, the body is too hot.
    pub safe_max_k: f32,
    /// Joules that warm the whole body by one kelvin: 70 kg at 3.5 J/(g·K).
    pub heat_capacity_j_per_k: f32,
    /// How readily heat passes through skin, W/(m·K). The poorer of it and a Cell's conductivity
    /// limits their exchange.
    pub conductivity: f32,
    /// The body's surface, in m², that touches the gas and liquid it is in, shared out among
    /// those Cells.
    pub immersed_area_m2: f32,
    /// The area of the soles, in m², that rests on the solids below, shared out among them.
    pub support_area_m2: f32,
    /// The most heat metabolism adds, or sheds, to hold the starting temperature, in watts.
    pub metabolic_watts: f32,
}

impl Default for Physiology {
    fn default() -> Self {
        Self {
            breath_interval_ticks: 10,
            breath_grams: 2,
            breath_hold_ticks: 50,
            max_health: 100,
            start_temperature_k: 310.0,
            safe_min_k: 308.0,
            safe_max_k: 312.0,
            heat_capacity_j_per_k: 245_000.0,
            conductivity: 0.5,
            immersed_area_m2: 2.0,
            support_area_m2: 0.25,
            metabolic_watts: 15.0,
        }
    }
}

/// The state of the player's body between Ticks. A World save keeps it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vitals {
    /// At zero, the body dies.
    pub health: u32,
    pub temperature_k: f32,
    /// Ticks until the next breath falls due. It stays at zero while a due breath can't be taken,
    /// so the breath is tried again every Tick.
    pub ticks_until_breath: u32,
    /// Ticks since the last successful breath.
    pub ticks_without_breath: u32,
    /// Carbon Dioxide breathed out but not yet released into the World, because every exit from
    /// the head Cell was blocked. It goes out the next time the head is in Oxygen and an exit is
    /// open. At most one breath.
    pub pending_exhale_grams: u32,
}

impl Vitals {
    /// A body as it starts: full health, at its starting temperature, a whole breath away from
    /// its first breath.
    pub fn new(rules: &Physiology) -> Self {
        Self {
            health: rules.max_health,
            temperature_k: rules.start_temperature_k,
            ticks_until_breath: rules.breath_interval_ticks,
            ticks_without_breath: 0,
            pending_exhale_grams: 0,
        }
    }

    /// Restores the body as it starts, after a death. A breath it still holds stays held, to be
    /// released exactly once, so no Mass is lost or made.
    pub fn respawn(&mut self, rules: &Physiology) {
        *self = Self {
            pending_exhale_grams: self.pending_exhale_grams,
            ..Self::new(rules)
        };
    }

    /// What is harming the body now.
    pub fn hazards(&self, rules: &Physiology) -> Hazards {
        Hazards {
            suffocating: self.ticks_without_breath > rules.breath_hold_ticks,
            too_cold: self.temperature_k < rules.safe_min_k,
            too_hot: self.temperature_k > rules.safe_max_k,
        }
    }
}

/// What is harming a body. Each costs one health per Tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hazards {
    /// Longer than [`Physiology::breath_hold_ticks`] without a successful breath.
    pub suffocating: bool,
    pub too_cold: bool,
    pub too_hot: bool,
}

impl Hazards {
    /// How many are active: the health they cost per Tick.
    pub fn count(self) -> u32 {
        u32::from(self.suffocating) + u32::from(self.too_cold) + u32::from(self.too_hot)
    }
}

/// A Cell the body touches, and its share of the contact: of the body's surface for a Cell it is
/// in, or of its soles for a Cell it stands on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyContact {
    pub pos: CellPos,
    /// From 0 to 1. The shares of one kind of contact add up to at most 1.
    pub share: f32,
}

impl BodyContact {
    pub const fn new(pos: CellPos, share: f32) -> Self {
        Self { pos, share }
    }
}

/// The Cells the player's body touches, by any of their addresses. A Cell named more than once is
/// one contact, with the shares added up.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyContacts {
    /// The Cell the body breathes from and exhales into.
    pub head: CellPos,
    /// The Cells the body is in. Their gas and liquid exchange heat with it.
    pub immersed: Vec<BodyContact>,
    /// The Cells under the feet, while standing. Their solids exchange heat with it.
    pub support: Vec<BodyContact>,
}

/// What one Tick did to the body.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BodyTick {
    /// Whether it breathed in Oxygen.
    pub breathed: bool,
    /// Joules the body took from the Cells it touches, negative if it gave them heat. The Cells
    /// lost exactly this. Metabolism comes after, and isn't counted.
    pub exchanged_joules: f64,
    /// Whether its health is zero. It does nothing more until it [respawns](Vitals::respawn).
    pub died: bool,
}

/// One Tick of the body in `sim`, after the simulation's own Tick.
pub(crate) fn advance(
    sim: &mut Simulation,
    vitals: &mut Vitals,
    contacts: &BodyContacts,
    rules: &Physiology,
) -> BodyTick {
    if vitals.health == 0 {
        return BodyTick {
            died: true,
            ..BodyTick::default()
        };
    }
    let rate = f64::from(sim.settings().conduction_multiplier) * f64::from(TICK_SECONDS);
    let exchanged_joules = exchange_heat(sim, vitals, contacts, rules, rate);
    regulate(vitals, rules, rate);
    let breathed = breathe(sim, vitals, contacts.head, rules);
    vitals.health = vitals.health.saturating_sub(vitals.hazards(rules).count());
    BodyTick {
        breathed,
        exchanged_joules,
        died: vitals.health == 0,
    }
}

/// The canonical address of `pos`, if the body may change that Cell: within the Active Region,
/// and off a Planet's protected floor.
fn changeable(sim: &Simulation, pos: CellPos) -> Option<CellPos> {
    let bounds = sim.bounds();
    let pos = bounds.canonical_cell(pos);
    (bounds.floor_y() != Some(pos.y) && sim.active_region().contains(locate(pos).0)).then_some(pos)
}

/// A Cell taking part in the exchange.
struct Exchange {
    pos: CellPos,
    cell: Cell,
    area_m2: f64,
    capacity_j_per_k: f64,
    conductivity: f64,
}

/// Moves heat between the body and the Cells it touches, and returns the joules the body gained.
fn exchange_heat(
    sim: &mut Simulation,
    vitals: &mut Vitals,
    contacts: &BodyContacts,
    rules: &Physiology,
    rate: f64,
) -> f64 {
    let mut exchanges: Vec<Exchange> = Vec::new();
    let kinds = [
        (
            &contacts.immersed,
            rules.immersed_area_m2,
            [Phase::Gas, Phase::Liquid],
        ),
        (&contacts.support, rules.support_area_m2, [Phase::Solid; 2]),
    ];
    for (list, area_m2, phases) in kinds {
        for contact in list {
            if contact.share.is_nan() || contact.share <= 0.0 {
                continue;
            }
            let Some(pos) = changeable(sim, contact.pos) else {
                continue;
            };
            let area_m2 = f64::from(area_m2) * f64::from(contact.share);
            if let Some(known) = exchanges.iter_mut().find(|known| known.pos == pos) {
                known.area_m2 += area_m2;
                continue;
            }
            let cell = sim.get(pos);
            let element = sim.elements().get(cell.element);
            if cell.element == ElementId::VACUUM || !phases.contains(&element.phase) {
                continue;
            }
            exchanges.push(Exchange {
                pos,
                cell,
                area_m2,
                capacity_j_per_k: f64::from(cell.mass_grams) * f64::from(element.specific_heat),
                conductivity: f64::from(rules.conductivity.min(element.conductivity)),
            });
        }
    }
    // The body adds up its flows in the same order whatever order the game listed them in.
    exchanges.sort_by_key(|exchange| (exchange.pos.x, exchange.pos.y, exchange.pos.z));

    let body_k = f64::from(vitals.temperature_k);
    let body_capacity = f64::from(rules.heat_capacity_j_per_k);
    let contacts = exchanges.len() as f64;
    let mut gained = 0.0;
    for exchange in exchanges {
        let Exchange {
            pos,
            cell,
            area_m2,
            capacity_j_per_k,
            conductivity,
        } = exchange;
        let difference = f64::from(cell.temperature_k) - body_k;
        if !(capacity_j_per_k > 0.0 && conductivity > 0.0 && difference.is_finite())
            || difference == 0.0
        {
            continue;
        }
        // Heat that would bring just this pair level. All contacts apply their flows at once, so
        // capping each at its share of this keeps the body's new temperature a blend of the
        // Cells' old ones.
        let to_equal = (difference * body_capacity * capacity_j_per_k
            / (body_capacity + capacity_j_per_k))
            .abs();
        let cap = to_equal / contacts;
        let joules = (conductivity * area_m2 * rate * difference).clamp(-cap, cap);
        gained += joules;
        let temperature_k = (f64::from(cell.temperature_k) - joules / capacity_j_per_k) as f32;
        sim.set(
            pos,
            Cell {
                temperature_k,
                ..cell
            },
        );
    }
    if body_capacity > 0.0 {
        vitals.temperature_k = (body_k + gained / body_capacity) as f32;
    }
    gained
}

/// Metabolism: returns the body towards its starting temperature, with at most the metabolic
/// heat one Tick allows.
fn regulate(vitals: &mut Vitals, rules: &Physiology, rate: f64) {
    let capacity = f64::from(rules.heat_capacity_j_per_k);
    let body_k = f64::from(vitals.temperature_k);
    let needed = (f64::from(rules.start_temperature_k) - body_k) * capacity;
    let available = f64::from(rules.metabolic_watts.max(0.0)) * rate;
    if capacity > 0.0 && needed.is_finite() {
        vitals.temperature_k = (body_k + needed.clamp(-available, available) / capacity) as f32;
    }
}

/// Breathes at `head` if a breath is due and the head is in Oxygen, first releasing a held one.
/// Says whether Oxygen was breathed in.
fn breathe(sim: &mut Simulation, vitals: &mut Vitals, head: CellPos, rules: &Physiology) -> bool {
    vitals.ticks_until_breath = vitals.ticks_until_breath.saturating_sub(1);
    if !in_oxygen(sim, head, rules.breath_grams) {
        // Holding breath: nothing goes in or out.
        vitals.ticks_without_breath = vitals.ticks_without_breath.saturating_add(1);
        return false;
    }
    let temperature_k = vitals.temperature_k;
    // A held breath goes out first, without breathing in again. The head then holds Carbon
    // Dioxide, so a breath due now stays due until Oxygen is back.
    if vitals.pending_exhale_grams > 0
        && sim.exhale(head, vitals.pending_exhale_grams, temperature_k)
    {
        vitals.pending_exhale_grams = 0;
    }
    let breathed = vitals.ticks_until_breath == 0
        && vitals.pending_exhale_grams == 0
        && inhale(sim, head, rules.breath_grams);
    if breathed {
        vitals.ticks_until_breath = rules.breath_interval_ticks;
        vitals.ticks_without_breath = 0;
        vitals.pending_exhale_grams = rules.breath_grams;
        if rules.breath_grams > 0 && sim.exhale(head, rules.breath_grams, temperature_k) {
            vitals.pending_exhale_grams = 0;
        }
    } else {
        vitals.ticks_without_breath = vitals.ticks_without_breath.saturating_add(1);
    }
    breathed
}

/// Whether the head Cell holds at least `grams` of Oxygen, and at least 1 g: the only place the
/// body breathes. Vacuum, liquid and any other gas hold none.
fn in_oxygen(sim: &Simulation, head: CellPos, grams: u32) -> bool {
    let Some(oxygen) = sim.elements().id_of("Oxygen") else {
        return false;
    };
    let Some(pos) = changeable(sim, head) else {
        return false;
    };
    let cell = sim.get(pos);
    cell.element == oxygen
        && sim.elements().get(oxygen).phase == Phase::Gas
        && cell.mass_grams >= grams.max(1)
}

/// Takes `grams` of Oxygen from the Cell at `head`, if it holds that much.
fn inhale(sim: &mut Simulation, head: CellPos, grams: u32) -> bool {
    if !in_oxygen(sim, head, grams) {
        return false;
    }
    let Some(pos) = changeable(sim, head) else {
        return false;
    };
    let cell = sim.get(pos);
    let left = cell.mass_grams - grams;
    let breathed_from = if left == 0 {
        Cell::VACUUM
    } else {
        Cell {
            mass_grams: left,
            ..cell
        }
    };
    sim.set(pos, breathed_from);
    true
}
