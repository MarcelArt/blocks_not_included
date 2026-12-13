//! Seeing through the fluid the camera is in (step 52): distance fog in that fluid's colour fades
//! far things into it and leaves near things clear.
//!
//! A gas at the eye fogs by [`gas_opacity`] of its Mass, the rule that draws it as cloud, which
//! [`super::clouds`] leaves out. The Atmosphere's gas is the exception (step 55): it is never
//! drawn as cloud, and from inside it this fog is its haze, by [`AtmosphereLook::haze`] rather
//! than its tint. A liquid fogs by its tint, while the eye is below its surface
//! ([`EyeFluid`]). Changes ease over [`FOG_EASE`]. The clouds of other gases are fogged by the
//! same fog (`assets/shaders/clouds.wesl`). While an Overlay is shown, or `fog 0` is set, there
//! is none.

use bevy::prelude::*;
use sim::{ElementId, ElementTable, Phase};

use super::AtmosphereLook;
use super::FluidEffects;
use super::eye::{EyeFluid, track_eye_fluid};
use crate::overlay::ShownOverlay;
use crate::player::Player;
use crate::session::Session;
use crate::sim_bridge::Elements;
use crate::world::{gas_opacity, opacity_at};

/// How long the fog takes to ease to a new fluid, or away, in seconds.
pub const FOG_EASE: f32 = 0.3;

/// The most of what lies behind one metre of fog may hide, so its density stays finite.
const MOST_OPAQUE: f32 = 0.99;

/// How close to its end, as a share of [`FOG_EASE`], an ease is taken as over: the frames' times
/// add up to 0.3 s give or take the rounding of `f32`.
const EASE_DONE: f32 = 1e-4;

/// The fog to see through: a linear colour and an exponential density per metre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogLook {
    pub color: [f32; 3],
    pub density: f32,
}

/// The fog for an eye in `fluid`, in a World whose Atmosphere is `atmosphere`: a gas fogs by
/// `gas_opacity` of its Mass and a liquid by its tint, but the Atmosphere's gas by the
/// Atmosphere's haze, whatever its tint. `None` (no fog) for no fluid or an untinted one. Opacity
/// per metre α becomes an exponential density of −ln(1 − α), so one metre of fog hides α of what
/// lies behind it.
pub fn fog_for(
    fluid: Option<(ElementId, u32)>,
    elements: &ElementTable,
    atmosphere: &AtmosphereLook,
) -> Option<FogLook> {
    let (id, mass_grams) = fluid?;
    let element = elements.get(id);
    let opacity = match element.phase {
        // The haze follows the Mass as a tint would, and belongs to the Atmosphere, not to the
        // gas's tint.
        Phase::Gas if atmosphere.gas_id(elements) == Some(id) => {
            opacity_at(mass_grams, atmosphere.haze, element.full_cell_grams())
        }
        Phase::Gas => gas_opacity(mass_grams, element),
        Phase::Liquid => element.tint,
        Phase::Solid | Phase::Vacuum => 0.0,
    };
    (opacity > 0.0).then(|| FogLook {
        color: element.color,
        // −ln(1 − α), precise for the faint gases.
        density: -(-opacity.min(MOST_OPAQUE)).ln_1p(),
    })
}

impl FogLook {
    /// This fog thinned to nothing: what is eased toward when there is no fog, so that only the
    /// density changes.
    fn cleared(self) -> Self {
        Self {
            density: 0.0,
            ..self
        }
    }

    /// `t` of the way from this fog to `to`, from 0 to 1, in a straight line.
    fn lerp(self, to: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            color: [0, 1, 2].map(|i| mix(self.color[i], to.color[i])),
            density: mix(self.density, to.density),
        }
    }
}

/// The fog shown, easing toward a target: each ease runs in a straight line from the fog shown
/// when its target was set, and reaches the target in exactly [`FOG_EASE`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FogEase {
    /// The fog shown when the ease toward `target` began.
    from: Option<FogLook>,
    /// The fog eased toward.
    target: Option<FogLook>,
    /// How far through the ease, from 0 to 1.
    progress: f32,
}

impl FogEase {
    /// One frame of easing the shown fog toward `target` over [`FOG_EASE`], returning the fog to
    /// show. Toward no fog, only the density falls, so the colour doesn't flash. Once the density
    /// reaches 0, `None`.
    pub fn step(&mut self, target: Option<FogLook>, dt: f32) -> Option<FogLook> {
        if target != self.target {
            self.from = self.shown();
            self.target = target;
            self.progress = 0.0;
        }
        self.progress = (self.progress + dt / FOG_EASE).min(1.0);
        if self.progress > 1.0 - EASE_DONE {
            self.progress = 1.0;
        }
        self.shown()
    }

    /// The fog shown now. From no fog, the ease starts from clear fog of the target's colour;
    /// toward none, it ends in clear fog of the colour it started from.
    fn shown(&self) -> Option<FogLook> {
        let from = self.from.or(self.target.map(FogLook::cleared))?;
        let to = self.target.unwrap_or(from.cleared());
        let look = if self.progress < 1.0 {
            from.lerp(to, self.progress)
        } else {
            to
        };
        (look.density > 0.0).then_some(look)
    }
}

/// The player camera's `DistanceFog` showing `look`: exponential, in its colour with alpha 1, with
/// no glow toward the sun. No fog is a density of 0. The camera spawns with `distance_fog(None)`.
pub fn distance_fog(look: Option<FogLook>) -> DistanceFog {
    let FogLook {
        color: [r, g, b],
        density,
    } = look.unwrap_or(FogLook {
        color: [0.0; 3],
        density: 0.0,
    });
    DistanceFog {
        color: LinearRgba::rgb(r, g, b).into(),
        directional_light_color: Color::NONE,
        falloff: FogFalloff::Exponential { density },
        ..default()
    }
}

/// Fogs the player's view in the fluid the eyes are in, while a World is open. Needs the clouds'
/// [`EyeFluid`] and the player's camera.
pub(super) struct ViewFogPlugin;

impl Plugin for ViewFogPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShownFog>()
            .add_systems(OnExit(Session::Open), |mut shown: ResMut<ShownFog>| {
                *shown = ShownFog::default();
            })
            .add_systems(
                Update,
                fog_the_view
                    .after(track_eye_fluid)
                    .run_if(in_state(Session::Open)),
            );
    }
}

/// The fog on the player's camera, and its ease toward the fog of the eye's fluid. Each World's
/// camera starts without fog, and so does this.
#[derive(Resource, Default)]
struct ShownFog {
    ease: FogEase,
    look: Option<FogLook>,
}

/// Eases the fog toward that of the fluid the eyes are in ([`fog_for`]), or toward none while
/// `fog` is off or an Overlay is shown, and puts it on the player's camera when it changes.
fn fog_the_view(
    time: Res<Time>,
    (eye, elements, effects, atmosphere): (
        Res<EyeFluid>,
        Res<Elements>,
        Res<FluidEffects>,
        Res<AtmosphereLook>,
    ),
    overlay: Option<Res<ShownOverlay>>,
    mut shown: ResMut<ShownFog>,
    mut fog: Single<&mut DistanceFog, With<Player>>,
) {
    let overlay_shown = overlay.is_some_and(|overlay| overlay.0.is_some());
    let target = if effects.fog && !overlay_shown {
        fog_for(eye.0, &elements, &atmosphere)
    } else {
        None
    };
    let look = shown.ease.step(target, time.delta_secs());
    if look != shown.look {
        shown.look = look;
        **fog = distance_fog(look);
    }
}

#[cfg(test)]
mod tests {
    use sim::Element;

    use super::*;

    /// One frame at 60 frames per second.
    const FRAME: f32 = 1.0 / 60.0;

    /// Oxygen, Carbon Dioxide and Steam as `assets/elements.ron` ships them, Water and Magma with
    /// their step-52 tints, and Hydrogen untinted.
    fn elements() -> ElementTable {
        let mut elements = ElementTable::new();
        let gas = |name, color, density, tint| {
            Element::new(name)
                .phase(Phase::Gas)
                .color(color)
                .density(density)
                .tint(tint)
        };
        let liquid = |name, color, density, tint| {
            Element::new(name)
                .phase(Phase::Liquid)
                .color(color)
                .density(density)
                .tint(tint)
        };
        elements.add(gas("Oxygen", [0.75, 0.85, 1.0], 1.43, 0.04));
        elements.add(gas("Carbon Dioxide", [0.1, 0.1, 0.1], 1.98, 0.12));
        elements.add(gas("Steam", [0.95, 0.95, 0.95], 0.6, 0.25));
        elements.add(gas("Hydrogen", [1.0, 0.75, 0.85], 0.0899, 0.0));
        elements.add(liquid("Water", [0.15, 0.35, 0.8], 1_000.0, 0.15));
        elements.add(liquid("Magma", [1.0, 0.35, 0.05], 2_600.0, 0.9));
        elements
    }

    /// No Atmosphere: every gas fogs by its tint, as before step 55.
    fn no_atmosphere() -> AtmosphereLook {
        AtmosphereLook {
            gas: None,
            haze: 0.0,
        }
    }

    /// The fog of an eye in `mass_grams` of the Element named `name`.
    fn fog(name: &str, mass_grams: u32) -> Option<FogLook> {
        fog_in(&no_atmosphere(), name, mass_grams)
    }

    /// The fog of an eye in `mass_grams` of the Element named `name`, in a World whose
    /// Atmosphere is `atmosphere`.
    fn fog_in(atmosphere: &AtmosphereLook, name: &str, mass_grams: u32) -> Option<FogLook> {
        let elements = elements();
        let id = elements.id_of(name).expect("a test Element");
        fog_for(Some((id, mass_grams)), &elements, atmosphere)
    }

    /// Asserts that `actual` is within 1e-4 of `expected`: the logarithms and square roots are
    /// `f32`, and so are the eased steps.
    fn assert_near(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 1e-4, "{actual} ≠ {expected}");
    }

    fn assert_look(actual: Option<FogLook>, color: [f32; 3], density: f32) {
        let actual = actual.expect("some fog");
        for (actual, expected) in actual.color.into_iter().zip(color) {
            assert_near(actual, expected);
        }
        assert_near(actual.density, density);
    }

    /// An ease already settled on `look`.
    fn settled_on(look: Option<FogLook>) -> FogEase {
        let mut ease = FogEase::default();
        // One step longer than the ease settles it.
        assert_eq!(ease.step(look, FOG_EASE * 2.0), look);
        ease
    }

    /// The fog shown after `frames` frames easing toward `target`.
    fn after_frames(ease: &mut FogEase, target: Option<FogLook>, frames: usize) -> Option<FogLook> {
        let mut shown = None;
        for _ in 0..frames {
            shown = ease.step(target, FRAME);
        }
        shown
    }

    #[test]
    fn a_gas_fogs_by_its_opacity_at_its_mass() {
        // Steam: one atmosphere is 0.6 × 1 m³ = 600 g, so 1,200 g is two, its full tint 0.25.
        // −ln(1 − 0.25) = −ln 0.75 ≈ 0.2877.
        assert_look(fog("Steam", 1_200), [0.95, 0.95, 0.95], 0.2877);
        // One atmosphere: α = 0.25 × √0.5 ≈ 0.1768, and −ln(1 − 0.1768) ≈ 0.1945.
        assert_look(fog("Steam", 600), [0.95, 0.95, 0.95], 0.1945);
    }

    #[test]
    fn a_liquid_fogs_by_its_tint() {
        // Water: −ln(1 − 0.15) = −ln 0.85 ≈ 0.1625, whatever its Mass.
        assert_look(fog("Water", 1_000_000), [0.15, 0.35, 0.8], 0.1625);
        assert_look(fog("Water", 100_000), [0.15, 0.35, 0.8], 0.1625);
        // Magma: −ln(1 − 0.9) = −ln 0.1 = ln 10 ≈ 2.3026.
        assert_look(fog("Magma", 2_600_000), [1.0, 0.35, 0.05], std::f32::consts::LN_10);
    }

    #[test]
    fn no_fluid_or_an_untinted_one_gives_no_fog() {
        assert_eq!(fog_for(None, &elements(), &no_atmosphere()), None);
        // Hydrogen has tint 0.
        assert_eq!(fog("Hydrogen", 180), None);
    }

    #[test]
    fn the_fog_eases_to_a_new_fluid_in_0_3_s() {
        // One atmosphere of each.
        let oxygen = fog("Oxygen", 1_430).unwrap();
        let carbon_dioxide = fog("Carbon Dioxide", 1_980).unwrap();
        let mut ease = settled_on(Some(oxygen));

        // 9 frames of 1/60 s is 0.15 s: halfway.
        let halfway = after_frames(&mut ease, Some(carbon_dioxide), 9);
        let mid = |a: f32, b: f32| (a + b) / 2.0;
        assert_look(
            halfway,
            [0, 1, 2].map(|i| mid(oxygen.color[i], carbon_dioxide.color[i])),
            mid(oxygen.density, carbon_dioxide.density),
        );
        // 9 more is 0.3 s: there.
        assert_eq!(
            after_frames(&mut ease, Some(carbon_dioxide), 9),
            Some(carbon_dioxide)
        );
        // And it stays there.
        assert_eq!(ease.step(Some(carbon_dioxide), FRAME), Some(carbon_dioxide));
    }

    #[test]
    fn leaving_a_fluid_fades_density_only() {
        let water = fog("Water", 1_000_000).unwrap();
        let mut ease = settled_on(Some(water));

        let mut density = water.density;
        for frame in 1..18 {
            let shown = ease.step(None, FRAME).expect("still fading");
            assert_eq!(shown.color, water.color, "frame {frame}");
            assert!(shown.density < density, "frame {frame}");
            density = shown.density;
        }
        // The 18th frame of 1/60 s ends the 0.3 s.
        assert_eq!(ease.step(None, FRAME), None);
        assert_eq!(ease.step(None, FRAME), None);
    }

    #[test]
    fn the_view_fog_in_the_atmospheres_gas_is_its_haze() {
        let elements = elements();
        let oxygen_atmosphere = AtmosphereLook {
            gas: Some("Oxygen".into()),
            haze: 0.001,
        };
        let oxygen = (elements.id_of("Oxygen").unwrap(), 1_430);
        let carbon_dioxide = (elements.id_of("Carbon Dioxide").unwrap(), 1_980);

        // Oxygen is the Atmosphere, with a haze of 0.001. At one atmosphere its opacity is
        // 0.001 × √0.5 ≈ 0.000707 and its density −ln(1 − 0.000707) ≈ 0.000707: step 54's fog,
        // whatever its tint says now.
        assert_look(
            fog_for(Some(oxygen), &elements, &oxygen_atmosphere),
            [0.75, 0.85, 1.0],
            0.000707,
        );

        // With no Atmosphere, the same eye fogs by its tint, 0.04: α ≈ 0.02828, and −ln(1 − 0.02828)
        // ≈ 0.02869.
        let none = no_atmosphere();
        assert_look(fog_for(Some(oxygen), &elements, &none), [0.75, 0.85, 1.0], 0.02869);

        // Carbon Dioxide isn't the Atmosphere, so it fogs by its tint either way: α = 0.12 × √0.5 ≈
        // 0.08485 and density −ln(1 − 0.08485) ≈ 0.08867 at one atmosphere.
        for atmosphere in [&oxygen_atmosphere, &none] {
            assert_look(
                fog_for(Some(carbon_dioxide), &elements, atmosphere),
                [0.1, 0.1, 0.1],
                0.08867,
            );
        }
    }

    #[test]
    fn entering_a_fluid_from_none_starts_clear() {
        let steam = fog("Steam", 1_200).unwrap();
        let mut ease = FogEase::default();
        assert_eq!(ease.step(None, FRAME), None);

        // The first frame starts from clear fog of Steam's colour: (1/60) ÷ 0.3 of its density.
        assert_look(
            ease.step(Some(steam), FRAME),
            steam.color,
            steam.density * FRAME / FOG_EASE,
        );
    }

    #[test]
    fn a_new_target_eases_from_the_fog_shown() {
        // A gas's Mass changes every Tick, so the target moves before an ease ends.
        let thin = fog("Steam", 600).unwrap();
        let thick = fog("Steam", 1_200).unwrap();
        let mut ease = settled_on(Some(thin));
        let shown = after_frames(&mut ease, Some(thick), 9).unwrap();
        // Halfway to the thick Steam, it fades out instead: from there, over a whole 0.3 s.
        assert_look(after_frames(&mut ease, None, 9), thin.color, shown.density / 2.0);
        assert_eq!(after_frames(&mut ease, None, 9), None);
    }
}
