//! The fluid the camera is in. The clouds leave its gas out ([`super::clouds`]), and the view fog
//! of step 52 takes its colour.

use bevy::prelude::*;
use sim::{Cell, CellPos, ElementId, ElementTable, Phase};

use crate::sim_bridge::Elements;
use crate::world::{WorldView, capacity_grams, liquid_fill};

/// The fluid the camera is in: the gas of its eye Cell, or a liquid when the eye is below that
/// Cell's surface (the swimming surface, `liquid_fill`). `None` in Vacuum, in a solid, or above
/// a liquid's surface. Updated every frame, before anything draws.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct EyeFluid(pub Option<(ElementId, u32)>);

impl EyeFluid {
    /// The Element of the fluid the camera is in, if any.
    pub fn element(self) -> Option<ElementId> {
        self.0.map(|(element, _)| element)
    }
}

/// The fluid an eye is in, as `(Element, Mass in grams)`, given its Cell, the Cell above it and
/// how far up its Cell it is, from 0 to 1: see [`EyeFluid`]. `None` for an unknown Cell.
pub fn eye_fluid(
    cell: Option<Cell>,
    above: Option<Cell>,
    height_in_cell: f32,
    elements: &ElementTable,
) -> Option<(ElementId, u32)> {
    let cell = cell?;
    let element = elements.get(cell.element);
    let inside = match element.phase {
        Phase::Gas => true,
        Phase::Liquid => {
            let same_above = above.is_some_and(|above| above.element == cell.element);
            height_in_cell < liquid_fill(cell.mass_grams, capacity_grams(element), same_above)
        }
        Phase::Solid | Phase::Vacuum => false,
    };
    inside.then_some((cell.element, cell.mass_grams))
}

/// Looks up the fluid the camera is in, from its eye Cell in the view, which finds Cells by any
/// address, so this works across a seam. Changes [`EyeFluid`] only when it does change.
pub(super) fn track_eye_fluid(
    camera: Single<&GlobalTransform, With<Camera3d>>,
    view: Res<WorldView>,
    elements: Res<Elements>,
    mut eye: ResMut<EyeFluid>,
) {
    let at = camera.translation();
    let cell = at.floor().as_ivec3();
    let lookup = |y: i32| view.cell(CellPos::new(cell.x, y, cell.z));
    let fluid = eye_fluid(
        lookup(cell.y),
        lookup(cell.y + 1),
        at.y - cell.y as f32,
        &elements,
    );
    eye.set_if_neq(EyeFluid(fluid));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::test_support::elements;

    fn cell(name: &str, mass_grams: u32) -> Cell {
        Cell {
            element: elements().id_of(name).expect("a test Element"),
            mass_grams,
            temperature_k: 293.15,
        }
    }

    #[test]
    fn the_eye_is_in_the_gas_of_its_cell() {
        let elements = elements();
        let oxygen = elements.id_of("Oxygen").unwrap();
        // A gas fills its Cell, so the eye is in it at any height.
        for height in [0.0, 0.5, 0.99] {
            assert_eq!(
                eye_fluid(Some(cell("Oxygen", 1_430)), None, height, &elements),
                Some((oxygen, 1_430))
            );
        }
        assert_eq!(
            eye_fluid(Some(Cell::VACUUM), None, 0.5, &elements),
            None
        );
        assert_eq!(
            eye_fluid(Some(cell("Granite", 2_700_000)), None, 0.5, &elements),
            None
        );
        // A Cell whose Chunk isn't loaded.
        assert_eq!(eye_fluid(None, None, 0.5, &elements), None);
    }

    #[test]
    fn the_eye_is_in_a_liquid_only_below_its_surface() {
        let elements = elements();
        let water = elements.id_of("Water").unwrap();
        // 500,000 g of 1,000,000 g: the surface stands halfway up the Cell.
        let half_full = Some(cell("Water", 500_000));
        assert_eq!(
            eye_fluid(half_full, None, 0.4, &elements),
            Some((water, 500_000))
        );
        assert_eq!(eye_fluid(half_full, None, 0.6, &elements), None);
        assert_eq!(
            eye_fluid(half_full, Some(cell("Oxygen", 1_430)), 0.6, &elements),
            None
        );
        // Under more Water, the Cell is full to its top.
        assert_eq!(
            eye_fluid(half_full, Some(cell("Water", 1_000)), 0.99, &elements),
            Some((water, 500_000))
        );
    }
}
