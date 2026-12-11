//! How opaque a gas Cell is drawn: one rule for the clouds (`crate::render`) and for the view fog
//! of the gas the eyes are in, so the two agree.

use sim::Element;

/// Two atmospheres: the Mass at which a gas Cell is drawn at its full tint.
pub const FULL_OPACITY_ATMOSPHERES: f32 = 2.0;

/// How opaque one metre of the gas `element` is at `mass_grams` in a Cell: its tint at two
/// atmospheres or more, and the square root of the fraction of that below, so a thin wisp still
/// shows. One atmosphere is Density × 1 m³.
pub fn gas_opacity(mass_grams: u32, element: &Element) -> f32 {
    opacity_at(mass_grams, element.tint, element.full_cell_grams())
}

/// [`gas_opacity`] for a gas of `tint` whose one atmosphere is `atmosphere_grams`, for callers
/// that work it out once per Element rather than once per Cell.
#[inline]
pub(crate) fn opacity_at(mass_grams: u32, tint: f32, atmosphere_grams: u32) -> f32 {
    let full = FULL_OPACITY_ATMOSPHERES * atmosphere_grams as f32;
    tint * (mass_grams as f32 / full).min(1.0).sqrt()
}

#[cfg(test)]
mod tests {
    use sim::Phase;

    use super::*;

    fn steam(tint: f32) -> Element {
        Element::new("Steam")
            .phase(Phase::Gas)
            .density(0.6)
            .tint(tint)
    }

    /// Asserts that `actual` is within 1e-4 of `expected`: the square roots are `f32`.
    fn assert_near(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 1e-4, "{actual} ≠ {expected}");
    }

    #[test]
    fn a_gas_reaches_its_tint_at_two_atmospheres() {
        // Density 0.6, so one atmosphere is 600 g, and two 1,200 g.
        let steam = steam(0.25);
        assert_near(gas_opacity(1_200, &steam), 0.25);
        // Denser than two atmospheres is no more opaque.
        assert_near(gas_opacity(2_400, &steam), 0.25);
        // One atmosphere: 0.25 × √(600 / 1,200) = 0.25 × √0.5 ≈ 0.1768.
        assert_near(gas_opacity(600, &steam), 0.1768);
        // A 5% wisp still shows: 0.25 × √(60 / 1,200) = 0.25 × √0.05 ≈ 0.0559.
        assert_near(gas_opacity(60, &steam), 0.0559);
    }

    #[test]
    fn an_untinted_gas_is_never_opaque() {
        let steam = steam(0.0);
        for mass_grams in [0, 1, 600, 1_200, 1_000_000] {
            assert_eq!(gas_opacity(mass_grams, &steam), 0.0, "{mass_grams} g");
        }
    }
}
