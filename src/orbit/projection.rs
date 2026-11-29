//! The prototype Planet seen as a globe (`docs/plans/28-seamless-planetary-flight.md`).
//!
//! The ground's x and z wrap, but a globe has only one wrap, round its equator. So the prototype
//! maps x to longitude, a full lap of x to a full turn, and z to latitude, from the north pole at
//! z = 0 to the south pole a lap of z later. The Z seam therefore lies at the poles: its two edges
//! are shown at opposite ends of the globe. Height maps to distance from the globe's centre, one
//! metre for one metre: the ground where a body stands, [`Globe::reference_y`], is the globe's
//! surface, at [`Globe::radius`].
//!
//! A lap of x round the equator is as long on the globe as on the ground, but nowhere else: a lap
//! of z covers only half a turn, and the laps of x shrink towards the poles, where all of them
//! meet in a point. There, longitude is ambiguous, and the projection falls back on a longitude it
//! is given: in flight, the last one the player had ([`Globe::to_ground`]).
//!
//! Its axes, in the orbital frame: the north pole is +y, and longitude turns from +x towards −z,
//! as a rotation about +y does. Positions are relative to the globe's centre. Ground positions are
//! continuous, not Cell addresses, and any lap's copy of a position maps to the same place.
//!
//! The ground frame at a place on the globe ([`Globe::ground_frame`]) turns the ground's axes onto
//! it: +x east, +y up and +z south, the ways a ground position moves as x, y and z grow. It is a
//! rotation, as the ground's axes are right-handed, so nothing is mirrored between the two.

use std::f32::consts::{PI, TAU};

use bevy::math::{Mat3, Quat, Vec2, Vec3};
use sim::{Bounds, CHUNK_SIZE};

/// How near a pole longitude counts as ambiguous, in Cells of z: a hundredth of a Cell. Positions
/// that near use the fallback longitude. Further out, `f32` still gives it within a tenth of a
/// Cell at every height flight reaches.
pub const POLAR_CAP_CELLS: f32 = 0.01;

/// A Planet whose x and z wrap, seen as a globe. See the module documentation.
#[derive(bevy::prelude::Resource, Clone, Copy, Debug, PartialEq)]
pub struct Globe {
    /// Cells around the Planet along x and z.
    around: Vec2,
    radius: f32,
    reference_y: f32,
}

impl Globe {
    /// The globe of a Planet reaching as far as `bounds` say, whose surface is the ground at
    /// `reference_y`, or `None` unless its x and z wrap. Its radius puts one lap of x round its
    /// equator.
    pub fn new(bounds: Bounds, reference_y: f32) -> Option<Self> {
        let [x, z] = bounds.wrap_chunks()?;
        let around = Vec2::new(x as f32, z as f32) * CHUNK_SIZE as f32;
        Some(Self {
            around,
            radius: around.x / TAU,
            reference_y,
        })
    }

    /// The distance from the centre to the surface, in metres.
    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// The height of the ground the surface stands for: where a body stands.
    pub fn reference_y(&self) -> f32 {
        self.reference_y
    }

    /// Cells around the Planet along x and z.
    pub fn around(&self) -> Vec2 {
        self.around
    }

    /// Where the ground position `ground`, any lap's copy, lies on the globe, from its centre.
    pub fn to_orbit(&self, ground: Vec3) -> Vec3 {
        let longitude = wrap(ground.x, self.around.x) / self.around.x * TAU;
        // From 0 at the north pole to π at the south pole.
        let colatitude = wrap(ground.z, self.around.y) / self.around.y * PI;
        let (sin_c, cos_c) = colatitude.sin_cos();
        let (sin_l, cos_l) = longitude.sin_cos();
        Vec3::new(sin_c * cos_l, cos_c, -sin_c * sin_l) * self.distance_at(ground.y)
    }

    /// The ground position at `orbital`, from the globe's centre: its canonical x and z, from 0
    /// up to the Planet's size, and its height. Within [`POLAR_CAP_CELLS`] of a pole, x is
    /// `fallback_x`.
    ///
    /// Feeding each frame's x back in as the next frame's fallback keeps the last longitude the
    /// player had outside that cap, so two flights into a pole from opposite sides come down on
    /// opposite sides.
    pub fn to_ground(&self, orbital: Vec3, fallback_x: f32) -> Vec3 {
        let colatitude = colatitude(orbital);
        let z = colatitude / PI * self.around.y;
        let x = if self.in_polar_cap(orbital) {
            fallback_x
        } else {
            (-orbital.z).atan2(orbital.x) / TAU * self.around.x
        };
        Vec3::new(
            wrap(x, self.around.x),
            self.height_at(orbital),
            wrap(z, self.around.y),
        )
    }

    /// The latitude and longitude of the ground position `ground`, in degrees: from 90 at the
    /// north pole to −90 at the south pole, and from 0 at the X seam round to just under 360.
    pub fn latitude_longitude(&self, ground: Vec3) -> (f32, f32) {
        let latitude = 90.0 - wrap(ground.z, self.around.y) / self.around.y * 180.0;
        let longitude = wrap(ground.x, self.around.x) / self.around.x * 360.0;
        (latitude, longitude)
    }

    /// The height of the ground position at `orbital`: its distance from the centre, less the
    /// radius, above [`reference_y`](Self::reference_y).
    pub fn height_at(&self, orbital: Vec3) -> f32 {
        orbital.length() - self.radius + self.reference_y
    }

    /// The distance from the centre of a ground position at height `y`.
    pub fn distance_at(&self, y: f32) -> f32 {
        self.radius + y - self.reference_y
    }

    /// Whether `orbital` lies within [`POLAR_CAP_CELLS`] of a pole, where longitude is ambiguous.
    pub fn in_polar_cap(&self, orbital: Vec3) -> bool {
        let cap = POLAR_CAP_CELLS / self.around.y * PI;
        let colatitude = colatitude(orbital);
        colatitude < cap || colatitude > PI - cap
    }

    /// The rotation that turns the ground's axes onto the globe at `orbital`: +x east, +y up and
    /// +z south. A heading or a velocity on the ground, turned by it, points the same way on the
    /// globe, and its inverse turns them back. Within the polar cap, east is that of
    /// `fallback_x`'s longitude, as for [`to_ground`](Self::to_ground).
    pub fn ground_frame(&self, orbital: Vec3, fallback_x: f32) -> Quat {
        let up = orbital.normalize();
        let x = self.to_ground(orbital, fallback_x).x;
        let (sin_l, cos_l) = (x / self.around.x * TAU).sin_cos();
        // The way longitude turns, level: exact away from the poles, and on them too.
        let east = Vec3::new(-sin_l, 0.0, -cos_l);
        let south = east.cross(up).normalize();
        let east = up.cross(south);
        Quat::from_mat3(&Mat3::from_cols(east, up, south)).normalize()
    }
}

/// The angle from the north pole, +y, to `orbital`: from 0 to π.
fn colatitude(orbital: Vec3) -> f32 {
    orbital.x.hypot(orbital.z).atan2(orbital.y)
}

/// `at` plus or minus whole laps of `around`, from 0 up to just below `around`.
fn wrap(at: f32, around: f32) -> f32 {
    let wrapped = at.rem_euclid(around);
    // Just below 0, `rem_euclid` can round up to `around` itself.
    if wrapped >= around { 0.0 } else { wrapped }
}
