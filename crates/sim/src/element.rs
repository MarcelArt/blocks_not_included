use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Identifies an [`Element`] within the [`ElementTable`] that issued it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ElementId(u16);

impl ElementId {
    /// Vacuum is built into every [`ElementTable`].
    pub const VACUUM: ElementId = ElementId(0);

    /// The Element of [`Cell::SEALED_EDGE`](crate::Cell), what phenomena see beyond the Active
    /// Region's edge. No table issues it, and every table looks it up as [`SEALED_EDGE`].
    pub(crate) const SEALED_EDGE: ElementId = ElementId(u16::MAX);

    /// This Element's position in its table, as a compact number for renderers.
    ///
    /// Vacuum is 0. In a table loaded with [`ElementTable::from_ron`], every other index is the
    /// Element's 1-based position in the file.
    // Renderers call this for every Cell they mesh, from another crate.
    #[inline]
    pub fn index(self) -> u16 {
        self.0
    }
}

/// Whether an Element is a solid, a liquid, a gas or vacuum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
pub enum Phase {
    Solid,
    Liquid,
    Gas,
    /// Only the built-in Vacuum is in this Phase.
    Vacuum,
}

impl Phase {
    /// How condensed this Phase is: solids most, gases least. Vacuum holds no matter, so it has
    /// no place on the scale.
    fn condensation(self) -> Option<u8> {
        match self {
            Phase::Gas => Some(0),
            Phase::Liquid => Some(1),
            Phase::Solid => Some(2),
            Phase::Vacuum => None,
        }
    }
}

/// A Phase Transition threshold: crossing `temperature_k` turns an Element into `into`, which
/// may be in the same Phase, as Grass withers into Dirt.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub temperature_k: f32,
    /// The name of the Element this one becomes.
    pub into: String,
}

/// Which of an Element's two Transitions: `low` (crossed by cooling) or `high` (by heating).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Low,
    High,
}

impl Side {
    fn opposite(self) -> Side {
        match self {
            Side::Low => Side::High,
            Side::High => Side::Low,
        }
    }

    pub(crate) fn of(self, element: &Element) -> Option<&Transition> {
        match self {
            Side::Low => element.low.as_ref(),
            Side::High => element.high.as_ref(),
        }
    }

    /// Whether a Transition on this side may turn a `from` Element into a `to` Element: `low`
    /// must lead to the same or a more condensed Phase and `high` to the same or a less condensed
    /// one. Vacuum is neither, so no Transition leads into or out of it.
    fn allows(self, from: Phase, to: Phase) -> bool {
        match (from.condensation(), to.condensation()) {
            (Some(from), Some(to)) => match self {
                Side::Low => to >= from,
                Side::High => to <= from,
            },
            _ => false,
        }
    }

    /// Whether a temperature lies past a threshold on this side: below it for `low`, above it
    /// for `high`. NaN is past nothing.
    pub(crate) fn is_past(self, temperature_k: f32, threshold_k: f32) -> bool {
        match self {
            Side::Low => temperature_k < threshold_k,
            Side::High => temperature_k > threshold_k,
        }
    }
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Side::Low => "low",
            Side::High => "high",
        })
    }
}

/// A kind of matter with fixed physical properties and exactly one Phase.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Element {
    pub name: String,
    pub phase: Phase,
    /// Linear RGB, the flat render colour.
    pub color: [f32; 3],
    /// kg/m³. Decides which Element sinks beneath another; a full liquid Cell holds
    /// `density × 1 m³`, and it is the default Mass for a placed solid.
    pub density: f32,
    /// Joules needed to warm one gram by one kelvin, J/(g·K).
    pub specific_heat: f32,
    /// How readily heat passes through, W/(m·K).
    pub conductivity: f32,
    /// How opaque one metre of a gas of this Element is drawn, from 0 to 1, at two atmospheres
    /// (2 × Density × 1 m³) or more. Below that, renderers draw it at this tint times the square
    /// root of its share of two atmospheres, so a thin wisp still shows. 0 for a gas that is never
    /// drawn. For a liquid, how opaque one metre of it is to an eye beneath its surface. Solids
    /// and Vacuum ignore it.
    #[serde(default)]
    pub tint: f32,
    /// How slowly a liquid of this Element spreads sideways, and how thick a layer it leaves when
    /// it stops: 1 (Water, as fluid as the simulation allows) to 100. It never changes how fast a
    /// liquid falls. Other Phases ignore it.
    #[serde(default = "default_viscosity")]
    pub viscosity: f32,
    /// How many Ticks a Survival player digs to take a whole Cell of this solid: from 1 to 1000,
    /// 20 when left out. Other Phases, and Bedrock, are never dug, whatever it says.
    #[serde(default = "default_dig_ticks")]
    pub dig_ticks: u32,
    /// Whether this solid is Loose (`CONTEXT.md`): not held in place, so a Cell of it falls
    /// whenever the Cell below holds gas, Vacuum or a liquid less dense than it. It never slides
    /// sideways. Only solids may be Loose; `false` when left out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loose: bool,
    /// Below `low.temperature_k` this Element becomes `low.into`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low: Option<Transition>,
    /// Above `high.temperature_k` this Element becomes `high.into`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high: Option<Transition>,
}

/// The Viscosity of an Element whose file entry leaves it out: as fluid as Water.
fn default_viscosity() -> f32 {
    1.0
}

/// The dig time of an Element whose file entry leaves it out, in Ticks.
fn default_dig_ticks() -> u32 {
    20
}

impl Element {
    /// How many Ticks digging a Cell of this Element takes, or `None` if it can't be dug.
    pub fn ticks_to_dig(&self) -> Option<u32> {
        (self.phase == Phase::Solid && self.name != "Bedrock").then_some(self.dig_ticks)
    }

    pub fn full_cell_grams(&self) -> u32 {
        ((f64::from(self.density) * 1000.0).round() as u32).max(1)
    }

    /// A new grey, untinted solid that isn't Loose, with no Density, heat capacity, conductivity
    /// or Phase Transitions, a Viscosity of 1 and a dig time of 20 Ticks; set those with the
    /// builder methods.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            phase: Phase::Solid,
            color: [0.5, 0.5, 0.5],
            density: 0.0,
            specific_heat: 0.0,
            conductivity: 0.0,
            tint: 0.0,
            viscosity: 1.0,
            dig_ticks: default_dig_ticks(),
            loose: false,
            low: None,
            high: None,
        }
    }

    pub fn phase(mut self, phase: Phase) -> Self {
        self.phase = phase;
        self
    }

    pub fn color(mut self, linear_rgb: [f32; 3]) -> Self {
        self.color = linear_rgb;
        self
    }

    pub fn density(mut self, kilograms_per_cubic_metre: f32) -> Self {
        self.density = kilograms_per_cubic_metre;
        self
    }

    pub fn specific_heat(mut self, joules_per_gram_kelvin: f32) -> Self {
        self.specific_heat = joules_per_gram_kelvin;
        self
    }

    pub fn conductivity(mut self, watts_per_metre_kelvin: f32) -> Self {
        self.conductivity = watts_per_metre_kelvin;
        self
    }

    /// How opaque one metre of a gas or liquid of this Element is drawn, from 0 to 1: see
    /// [`Element::tint`](struct@Element#structfield.tint).
    pub fn tint(mut self, tint: f32) -> Self {
        self.tint = tint;
        self
    }

    /// How slowly a liquid of this Element spreads sideways and how thick a layer it leaves, from
    /// 1 to 100.
    pub fn viscosity(mut self, viscosity: f32) -> Self {
        self.viscosity = viscosity;
        self
    }

    /// How many Ticks a Survival player digs to take a whole Cell of this solid, from 1 to 1000.
    pub fn dig_ticks(mut self, ticks: u32) -> Self {
        self.dig_ticks = ticks;
        self
    }

    /// Whether this solid is Loose, so a Cell of it falls into gas, Vacuum or a lighter liquid
    /// below it. Only solids may be Loose.
    pub fn loose(mut self, loose: bool) -> Self {
        self.loose = loose;
        self
    }

    /// Below `temperature_k`, this Element becomes the Element named `into`.
    pub fn low(mut self, temperature_k: f32, into: impl Into<String>) -> Self {
        self.low = Some(Transition {
            temperature_k,
            into: into.into(),
        });
        self
    }

    /// Above `temperature_k`, this Element becomes the Element named `into`.
    pub fn high(mut self, temperature_k: f32, into: impl Into<String>) -> Self {
        self.high = Some(Transition {
            temperature_k,
            into: into.into(),
        });
        self
    }
}

/// Why an [`ElementTable`] was rejected. Rule numbers refer to `docs/plans/01-element-model.md`.
#[derive(Clone, Debug, PartialEq)]
pub enum ElementError {
    InvalidBedrock,
    /// The text is not a well-formed Elements file.
    Parse(String),
    /// Rule 1: an Element has an empty name, so it is identified by its [`ElementId::index`],
    /// which is also its 1-based position in the Elements file.
    EmptyName {
        index: u16,
    },
    /// Rule 1: the file lists `"Vacuum"`, which every table already has built in.
    ReservedName,
    /// Rule 1: two Elements share a name.
    DuplicateName {
        element: String,
    },
    /// Rule 2: a Transition names an Element the table doesn't hold.
    UnknownTarget {
        element: String,
        side: Side,
        into: String,
    },
    /// Rule 3: a `low` Transition leads to a less condensed Phase, or a `high` one to a more
    /// condensed Phase. Leading into the same Phase is allowed (step 57). Vacuum is never a valid
    /// target.
    WrongDirection {
        element: String,
        phase: Phase,
        side: Side,
        into: String,
        into_phase: Phase,
    },
    /// Rule 4: `element`'s `side` Transition turns it into `into` at `temperature_k`, but
    /// `into`'s opposite threshold, at `opposite_k`, would turn it again straight away.
    NoHysteresisGap {
        element: String,
        side: Side,
        temperature_k: f32,
        into: String,
        opposite_k: f32,
    },
    /// Rule 4: an Element's own `low` threshold is not below its `high` threshold.
    LowNotBelowHigh {
        element: String,
        low_k: f32,
        high_k: f32,
    },
    /// Rule 5: a property is out of range. Density and specific heat must be above zero,
    /// conductivity must not be negative, tint must be from 0 to 1 (step 13), Viscosity must be
    /// from 1 to 100 (step 45), and the dig time from 1 to 1000 Ticks (step 57).
    InvalidProperty {
        element: String,
        /// `"density"`, `"specific_heat"`, `"conductivity"`, `"tint"`, `"viscosity"` or
        /// `"dig_ticks"`.
        property: &'static str,
        value: f32,
    },
    /// A listed Element is in the vacuum Phase, which belongs to the built-in Vacuum alone
    /// (`CONTEXT.md`).
    VacuumPhase {
        element: String,
    },
    /// A Loose Element (step 58) isn't a solid: only solids may be Loose.
    LooseNotSolid {
        element: String,
    },
    /// A replacement table (step 15) lacks an Element of the current one, which Cells may hold:
    /// it was removed or renamed.
    MissingElement {
        element: String,
    },
    /// A replacement table (step 15) holds an Element of the current one at another position.
    /// Cells refer to an Element by its position, from the 1-based `from` to `to`.
    ElementMoved {
        element: String,
        from: u16,
        to: u16,
    },
}

impl fmt::Display for ElementError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBedrock => {
                f.write_str("Bedrock must be solid, insulating and have no Phase Transition")
            }
            Self::Parse(message) => write!(f, "the Elements file is not valid RON: {message}"),
            Self::EmptyName { index } => write!(f, "Element #{index} has an empty name"),
            Self::ReservedName => write!(f, "\"Vacuum\" is built in, so it must not be listed"),
            Self::DuplicateName { element } => write!(f, "{element:?} is listed more than once"),
            Self::UnknownTarget {
                element,
                side,
                into,
            } => write!(
                f,
                "{element:?}'s {side} Transition names {into:?}, which is not an Element"
            ),
            Self::WrongDirection {
                element,
                phase,
                side,
                into,
                into_phase,
            } => {
                let needed = match side {
                    Side::Low => "more",
                    Side::High => "less",
                };
                write!(
                    f,
                    "{element:?} ({phase:?}) has a {side} Transition into {into:?} ({into_phase:?}), \
                     but a {side} Transition must lead into the same or a {needed} condensed Phase"
                )
            }
            Self::NoHysteresisGap {
                element,
                side,
                temperature_k,
                into,
                opposite_k,
            } => {
                let (crossing, needed) = match side {
                    Side::Low => ("below", "above"),
                    Side::High => ("above", "below"),
                };
                let opposite = side.opposite();
                write!(
                    f,
                    "{element:?} becomes {into:?} {crossing} {temperature_k} K, so {into:?}'s \
                     {opposite} threshold must be {needed} {temperature_k} K, not {opposite_k} K"
                )
            }
            Self::LowNotBelowHigh {
                element,
                low_k,
                high_k,
            } => write!(
                f,
                "{element:?}'s low threshold ({low_k} K) must be below its high threshold ({high_k} K)"
            ),
            Self::InvalidProperty {
                element,
                property,
                value,
            } => {
                let needed = match *property {
                    "conductivity" => "at least 0",
                    "tint" => "from 0 to 1",
                    "viscosity" => "from 1 to 100",
                    "dig_ticks" => "from 1 to 1000",
                    _ => "above 0",
                };
                write!(
                    f,
                    "{element:?} has {property} {value}, but it must be {needed}"
                )
            }
            Self::VacuumPhase { element } => write!(
                f,
                "{element:?} is in the vacuum Phase, which only the built-in Vacuum may be"
            ),
            Self::LooseNotSolid { element } => {
                write!(f, "{element:?} is Loose, but only a solid can be")
            }
            Self::MissingElement { element } => write!(
                f,
                "{element:?} is gone, but Cells may hold it: Elements can be appended, but not \
                 removed or renamed"
            ),
            Self::ElementMoved { element, from, to } => write!(
                f,
                "{element:?} moved from #{from} to #{to}, but Cells refer to Elements by position: \
                 append new Elements at the end instead"
            ),
        }
    }
}

impl std::error::Error for ElementError {}

/// The Element beyond the Active Region's sealed, insulated edge: a solid that conducts no heat.
static SEALED_EDGE: Element = Element {
    name: String::new(),
    phase: Phase::Solid,
    color: [0.0; 3],
    density: 0.0,
    specific_heat: 0.0,
    conductivity: 0.0,
    tint: 0.0,
    viscosity: 1.0,
    dig_ticks: 20,
    loose: false,
    low: None,
    high: None,
};

/// The layout of `assets/elements.ron`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ElementsFile {
    elements: Vec<Element>,
}

/// The layout of `assets/elements.ron`, for writing one.
#[derive(Serialize)]
struct ElementsFileRef<'a> {
    elements: &'a [Element],
}

/// Every Element the simulation knows about. Vacuum is always present.
///
/// Two tables are equal when they list equal Elements in the same order.
#[derive(Clone, Debug, PartialEq)]
pub struct ElementTable {
    elements: Vec<Element>,
}

impl ElementTable {
    /// Checks the properties that keep a generated Planet’s protected floor inert.
    pub fn check_bedrock(&self) -> Result<(), ElementError> {
        if self.id_of("Bedrock").is_some_and(|id| {
            let e = self.get(id);
            e.phase == Phase::Solid && e.conductivity == 0.0 && e.low.is_none() && e.high.is_none()
        }) {
            Ok(())
        } else {
            Err(ElementError::InvalidBedrock)
        }
    }

    pub fn new() -> Self {
        Self {
            elements: vec![
                Element::new("Vacuum")
                    .phase(Phase::Vacuum)
                    .color([0.0, 0.0, 0.0]),
            ],
        }
    }

    /// Parses an Elements file such as `assets/elements.ron`, then [validates](Self::validate) it.
    ///
    /// Elements receive ids in file order, after the built-in Vacuum.
    pub fn from_ron(text: &str) -> Result<ElementTable, ElementError> {
        let file: ElementsFile =
            ron::from_str(text).map_err(|error| ElementError::Parse(error.to_string()))?;
        let mut table = ElementTable::new();
        for element in file.elements {
            table.add(element);
        }
        table.validate()?;
        Ok(table)
    }

    /// Writes the table as an Elements file, which [`from_ron`](Self::from_ron) reads back as an
    /// equal table, provided the table is valid. Every number is written exactly.
    pub fn to_ron(&self) -> String {
        let file = ElementsFileRef {
            elements: &self.elements[1..],
        };
        // Writing fails only for values RON can't represent, such as maps with non-string keys,
        // which an Element doesn't hold.
        ron::ser::to_string_pretty(&file, ron::ser::PrettyConfig::default())
            .expect("an Element table can be written as RON")
    }

    pub fn add(&mut self, element: Element) -> ElementId {
        let id = u16::try_from(self.elements.len())
            .ok()
            .map(ElementId)
            .filter(|&id| id != ElementId::SEALED_EDGE)
            .expect("too many Elements");
        self.elements.push(element);
        id
    }

    /// Checks the rules every playable table follows, reporting the first one broken.
    ///
    /// [`Simulation::new`](crate::Simulation::new) doesn't call this, so tests can use
    /// deliberately partial Elements.
    pub fn validate(&self) -> Result<(), ElementError> {
        let mut names = HashSet::new();
        for (id, element) in self.listed() {
            self.validate_properties(id, element, &mut names)?;
        }
        for (_, element) in self.listed() {
            for side in [Side::Low, Side::High] {
                if let Some(transition) = side.of(element) {
                    self.validate_transition(element, side, transition)?;
                }
            }
            if let (Some(low), Some(high)) = (&element.low, &element.high)
                && !Side::Low.is_past(low.temperature_k, high.temperature_k)
            {
                return Err(ElementError::LowNotBelowHigh {
                    element: element.name.clone(),
                    low_k: low.temperature_k,
                    high_k: high.temperature_k,
                });
            }
        }
        Ok(())
    }

    /// Rules 1 and 5, the ranges of tint, Viscosity and dig time, the vacuum Phase rule, and the rule
    /// that only solids are Loose, for one listed Element.
    fn validate_properties<'a>(
        &self,
        id: ElementId,
        element: &'a Element,
        names: &mut HashSet<&'a str>,
    ) -> Result<(), ElementError> {
        let name = || element.name.clone();
        if element.name.is_empty() {
            return Err(ElementError::EmptyName { index: id.index() });
        }
        if element.name == self.get(ElementId::VACUUM).name {
            return Err(ElementError::ReservedName);
        }
        if !names.insert(&element.name) {
            return Err(ElementError::DuplicateName { element: name() });
        }
        if element.phase == Phase::Vacuum {
            return Err(ElementError::VacuumPhase { element: name() });
        }
        if element.loose && element.phase != Phase::Solid {
            return Err(ElementError::LooseNotSolid { element: name() });
        }
        // Each check holds only for an in-range number, so NaN fails all of them.
        for (property, value, in_range) in [
            ("density", element.density, element.density > 0.0),
            (
                "specific_heat",
                element.specific_heat,
                element.specific_heat > 0.0,
            ),
            (
                "conductivity",
                element.conductivity,
                element.conductivity >= 0.0,
            ),
            ("tint", element.tint, (0.0..=1.0).contains(&element.tint)),
            (
                "viscosity",
                element.viscosity,
                (1.0..=100.0).contains(&element.viscosity),
            ),
            (
                "dig_ticks",
                element.dig_ticks as f32,
                (1..=1000).contains(&element.dig_ticks),
            ),
        ] {
            if !in_range {
                return Err(ElementError::InvalidProperty {
                    element: name(),
                    property,
                    value,
                });
            }
        }
        Ok(())
    }

    /// Rules 2, 3 and the cross-Element half of rule 4, for one Transition.
    fn validate_transition(
        &self,
        element: &Element,
        side: Side,
        transition: &Transition,
    ) -> Result<(), ElementError> {
        let Some(into) = self.id_of(&transition.into).map(|id| self.get(id)) else {
            return Err(ElementError::UnknownTarget {
                element: element.name.clone(),
                side,
                into: transition.into.clone(),
            });
        };
        if !side.allows(element.phase, into.phase) {
            return Err(ElementError::WrongDirection {
                element: element.name.clone(),
                phase: element.phase,
                side,
                into: into.name.clone(),
                into_phase: into.phase,
            });
        }
        // A Cell that has just crossed this threshold is `into`. `into`'s opposite threshold must
        // lie strictly beyond this one, on its own side, so the Cell has a gap to cross back.
        let opposite_side = side.opposite();
        if let Some(opposite) = opposite_side.of(into)
            && !opposite_side.is_past(opposite.temperature_k, transition.temperature_k)
        {
            return Err(ElementError::NoHysteresisGap {
                element: element.name.clone(),
                side,
                temperature_k: transition.temperature_k,
                into: into.name.clone(),
                opposite_k: opposite.temperature_k,
            });
        }
        Ok(())
    }

    /// Checks that `replacement` holds every Element of this table under the same name and at the
    /// same position, so every [`ElementId`] issued by this table still means the same Element.
    pub(crate) fn check_replacement(&self, replacement: &ElementTable) -> Result<(), ElementError> {
        replacement.check_holds(
            self.listed()
                .map(|(id, element)| (usize::from(id.index()), element.name.as_str())),
        )
    }

    /// Checks that this table holds an Element called each of `names` at the position given with
    /// it, reporting the first one it doesn't with [`ElementError::MissingElement`] or
    /// [`ElementError::ElementMoved`].
    pub(crate) fn check_holds<'a>(
        &self,
        names: impl IntoIterator<Item = (usize, &'a str)>,
    ) -> Result<(), ElementError> {
        for (position, name) in names {
            match self.id_of(name) {
                None => {
                    return Err(ElementError::MissingElement {
                        element: name.to_owned(),
                    });
                }
                Some(moved_to) if usize::from(moved_to.index()) != position => {
                    return Err(ElementError::ElementMoved {
                        element: name.to_owned(),
                        from: u16::try_from(position).unwrap_or(u16::MAX),
                        to: moved_to.index(),
                    });
                }
                Some(_) => {}
            }
        }
        Ok(())
    }

    /// Every Element except the built-in Vacuum.
    fn listed(&self) -> impl Iterator<Item = (ElementId, &Element)> {
        self.iter().skip(1)
    }

    /// The Element `id` refers to.
    ///
    /// # Panics
    ///
    /// If `id` was issued by a different table that holds more Elements.
    pub fn get(&self, id: ElementId) -> &Element {
        if id == ElementId::SEALED_EDGE {
            return &SEALED_EDGE;
        }
        &self.elements[usize::from(id.0)]
    }

    /// The id of the Element at `index`, as [`ElementId::index`] numbers it, if the table holds
    /// one there. Reads Cells stored by their Element's index back.
    pub fn id_at(&self, index: u16) -> Option<ElementId> {
        (usize::from(index) < self.elements.len()).then_some(ElementId(index))
    }

    /// The id of the Element called `name`, if there is one.
    pub fn id_of(&self, name: &str) -> Option<ElementId> {
        self.iter()
            .find(|(_, element)| element.name == name)
            .map(|(id, _)| id)
    }

    /// Every Element in id order, starting with Vacuum.
    pub fn iter(&self) -> impl Iterator<Item = (ElementId, &Element)> {
        // `add` keeps the length within u16, so every index fits.
        (0..).map(ElementId).zip(&self.elements)
    }
}

impl Default for ElementTable {
    fn default() -> Self {
        Self::new()
    }
}
