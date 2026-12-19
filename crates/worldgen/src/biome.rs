//! The Biomes a Planet's surface is split into (`docs/plans/61-biomes.md`): which one a column
//! lies in, and the temperatures each starts at. Where on the surface each lies is in `layout.rs`,
//! and the ground Elements each lays down are in `lib.rs`.

/// A region of a Planet's surface with its own ground Elements and starting temperatures
/// (`CONTEXT.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Biome {
    /// Grass over Dirt, under an Atmosphere at 293 K.
    Temperate,
    /// Sand over Sandstone, under an Atmosphere at 318 K.
    Desert,
    /// An Ice sheet over Dirt, under an Atmosphere at 253 K.
    Tundra,
}

impl Biome {
    /// The Biome's name, as the glossary gives it.
    pub fn name(self) -> &'static str {
        match self {
            Biome::Temperate => "Temperate",
            Biome::Desert => "Desert",
            Biome::Tundra => "Tundra",
        }
    }

    /// The Atmosphere's temperature over this Biome, and the ground's at its surface, in kelvin.
    pub(crate) fn temperatures_k(self) -> (f32, f32) {
        match self {
            Biome::Temperate => (293.0, 288.0),
            Biome::Desert => (318.0, 313.0),
            Biome::Tundra => (253.0, 258.0),
        }
    }
}
