//! The prototype Planet as a globe (`docs/plans/28-seamless-planetary-flight.md`): x maps to
//! longitude and z to latitude, with the Z seam at the poles, and heights map to distance from the
//! globe's centre. The projection works on continuous positions, apart from canonical Cell
//! addresses.

use std::f32::consts::FRAC_1_SQRT_2;

use bevy::math::{Quat, Vec3};
use blocks_not_included::orbit::{GLOBE_LANDMARKS, Globe, REFERENCE_Y};
use sim::Bounds;
use worldgen::PrototypePlanet;

/// Cells around the prototype Planet along x and z.
const AROUND: f32 = 512.0;

fn globe() -> Globe {
    Globe::new(PrototypePlanet::BOUNDS, REFERENCE_Y).expect("the prototype Planet wraps")
}

/// How far apart two coordinates along a wrapped axis are, the short way round.
fn wrapped(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(AROUND);
    d.min(AROUND - d)
}

/// Asserts that two ground points lie within one Cell of each other along each axis, the short
/// way round along x and z.
#[track_caller]
fn assert_within_one_cell(actual: Vec3, expected: Vec3) {
    assert!(
        wrapped(actual.x, expected.x) < 1.0
            && (actual.y - expected.y).abs() < 1.0
            && wrapped(actual.z, expected.z) < 1.0,
        "{actual} is more than a Cell from {expected}"
    );
}

#[track_caller]
fn assert_near(actual: Vec3, expected: Vec3, tolerance: f32) {
    assert!(
        actual.distance(expected) < tolerance,
        "{actual} is not within {tolerance} of {expected}"
    );
}

/// The middle of the floor of the Cell a landmark lists.
fn landmark(name: &str) -> Vec3 {
    let pos = PrototypePlanet::LANDMARKS
        .iter()
        .find(|landmark| landmark.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
        .pos;
    Vec3::new(pos.x as f32 + 0.5, pos.y as f32, pos.z as f32 + 0.5)
}

#[test]
fn one_lap_of_x_runs_round_the_equator_of_a_globe_whose_surface_is_the_ground() {
    let globe = globe();
    // 512 Cells round the equator: a radius of 512 / 2π = 81.487 m, at y = 0, where a body
    // stands on the prototype Planet's ground.
    assert!((globe.radius() - 81.487).abs() < 1e-3, "{}", globe.radius());
    assert_eq!(globe.reference_y(), 0.0);
    // A point 10 m up stands 10 m further from the centre, wherever it is.
    for ground in [Vec3::new(0.0, 0.0, 256.0), Vec3::new(100.0, 0.0, 40.0)] {
        let raised = ground + Vec3::Y * 10.0;
        let gained = globe.to_orbit(raised).length() - globe.to_orbit(ground).length();
        assert!((gained - 10.0).abs() < 1e-3, "{gained}");
    }
    // The sandbox has no globe.
    assert!(Globe::new(Bounds::INFINITE, REFERENCE_Y).is_none());
}

#[test]
fn the_two_landmarks_on_the_globe_are_the_z_seam_pond_and_the_far_side_pyramid() {
    let names = GLOBE_LANDMARKS.map(|landmark| landmark.name);
    assert_eq!(names, ["Z seam pond", "Far-side pyramid"]);
    for landmark in GLOBE_LANDMARKS {
        assert!(PrototypePlanet::LANDMARKS.contains(&landmark));
    }
}

#[test]
fn both_landmarks_project_onto_the_globe_and_back_to_within_one_cell() {
    let globe = globe();
    // (ground point, its place on the globe, worked out apart from the game's code.)
    let cases = [
        // The pond's middle, (20.5, −1, 0.5): longitude 20.5 / 512 × 360° = 14.4°, half a Cell
        // of z from the north pole (0.5 / 512 × 180° = 0.18°), 1 m below the surface.
        (landmark("Z seam pond"), Vec3::new(0.2392, 80.4870, -0.0615)),
        // The pyramid's middle, (256.5, 0, 256.5): longitude 180.35°, latitude −0.18°, on the
        // surface. Half a Cell of x is 0.5 m along the equator, here along +z; half a Cell of z
        // is 0.25 m of latitude, since z is squeezed into half a lap.
        (
            landmark("Far-side pyramid"),
            Vec3::new(-81.4854, -0.2500, 0.5000),
        ),
    ];
    for (ground, on_globe) in cases {
        // Ground to orbit.
        let orbital = globe.to_orbit(ground);
        assert_near(orbital, on_globe, 1e-3);
        // Orbit to ground, from where the globe draws it: the longitude the position gives,
        // whatever the fallback.
        for fallback_x in [0.0, 300.0] {
            assert_within_one_cell(globe.to_ground(on_globe, fallback_x), ground);
        }
        // And the round trip, much closer than a Cell.
        let back = globe.to_ground(orbital, ground.x);
        assert_within_one_cell(back, ground);
        assert!(
            wrapped(back.x, ground.x) < 1e-3 && wrapped(back.z, ground.z) < 1e-3,
            "{back}"
        );
    }
}

#[test]
fn a_longitude_near_its_wrap_comes_back_on_its_own_side_of_the_x_seam() {
    let globe = globe();
    // A quarter of a Cell either side of the X seam, on the equator (z = 256): 0.5 m apart on
    // the globe, as on the ground.
    let before = Vec3::new(511.75, 0.0, 256.0);
    let after = Vec3::new(0.25, 0.0, 256.0);
    assert_near(globe.to_orbit(before), Vec3::new(81.4869, 0.0, 0.25), 1e-3);
    assert_near(globe.to_orbit(after), Vec3::new(81.4869, 0.0, -0.25), 1e-3);
    // Each comes back on its own side, by its canonical x.
    for ground in [before, after] {
        let back = globe.to_ground(globe.to_orbit(ground), 100.0);
        assert_within_one_cell(back, ground);
        assert!(wrapped(back.x, ground.x) < 1e-3, "{back}");
        assert!((0.0..AROUND).contains(&back.x), "{back}");
    }
    // A local address a lap away, or just short of the seam on its −x side, is the same place.
    assert_near(
        globe.to_orbit(Vec3::new(-0.25, 0.0, 256.0)),
        globe.to_orbit(before),
        1e-3,
    );
    assert_near(
        globe.to_orbit(Vec3::new(512.25, 0.0, 256.0 + 512.0)),
        globe.to_orbit(after),
        1e-3,
    );
    let back = globe.to_ground(globe.to_orbit(Vec3::new(-0.25, 0.0, 256.0)), 0.0);
    assert!((back.x - 511.75).abs() < 1e-3, "{back}");
}

#[test]
fn at_a_pole_the_last_longitude_holds_so_opposite_approaches_land_apart() {
    let globe = globe();
    let r = globe.radius() + 10.0;
    let north_pole = Vec3::new(0.0, r, 0.0);
    // Exactly at a pole, longitude is ambiguous, so the fallback decides it. z is the Z seam:
    // the north pole is z = 0.
    assert_eq!(globe.to_ground(north_pole, 0.0), Vec3::new(0.0, 10.0, 0.0));
    let at = globe.to_ground(north_pole, 256.0);
    assert_within_one_cell(at, Vec3::new(256.0, 10.0, 0.0));
    assert!(globe.in_polar_cap(north_pole));

    // Flying in towards the pole along x = 0, or along x = 256 from the other side, each frame
    // feeding the last x back in as the fallback, as flight does: each comes down on its own
    // side.
    let approach = |x: f32| {
        let mut fallback = x;
        for z in [8.0, 2.0, 0.5, 0.05] {
            let p = globe.to_orbit(Vec3::new(x, 10.0, z));
            assert!(!globe.in_polar_cap(p), "z = {z}");
            fallback = globe.to_ground(p, fallback).x;
        }
        globe.to_ground(north_pole, fallback)
    };
    let (from_0, from_256) = (approach(0.0), approach(256.0));
    assert!(wrapped(from_0.x, 0.0) < 1e-2, "{from_0}");
    assert!(wrapped(from_256.x, 256.0) < 1e-2, "{from_256}");

    // Just short of the Z seam from either side, the globe puts the two at opposite poles, and
    // the ground two hundredths of a Cell apart, either side of z = 0.
    let north = globe.to_orbit(Vec3::new(20.0, 10.0, 0.01));
    let south = globe.to_orbit(Vec3::new(20.0, 10.0, 511.99));
    assert!(
        north.y > r - 1e-3 && south.y < -r + 1e-3,
        "{north}, {south}"
    );
    let (north, south) = (globe.to_ground(north, 20.0), globe.to_ground(south, 20.0));
    assert!((north.z - 0.01).abs() < 1e-3, "{north}");
    assert!((south.z - 511.99).abs() < 1e-3, "{south}");
    assert_ne!(north.z, south.z);
    // The south pole is on the same seam.
    let south_pole = globe.to_ground(Vec3::new(0.0, -r, 0.0), 40.0);
    assert!(wrapped(south_pole.z, 0.0) < 1e-3, "{south_pole}");
    assert_eq!(south_pole.x, 40.0);
}

#[test]
fn the_ground_frame_turns_headings_onto_the_globe_the_way_positions_move() {
    let globe = globe();
    let step = 0.01;
    for ground in [
        landmark("Far-side pyramid"),
        landmark("Z seam pond"),
        Vec3::new(100.0, 30.0, 140.0),
        Vec3::new(511.9, 70.0, 400.0),
    ] {
        let orbital = globe.to_orbit(ground);
        let frame = globe.ground_frame(orbital, ground.x);
        // Up is away from the centre. Ground +x and +z point the way the ground point moves on
        // the globe as x and z grow: no axis is mirrored.
        let along = |axis: Vec3| {
            (globe.to_orbit(ground + axis * step) - globe.to_orbit(ground - axis * step))
                .normalize()
        };
        assert_near(frame * Vec3::Y, orbital.normalize(), 1e-3);
        assert_near(frame * Vec3::X, along(Vec3::X), 1e-2);
        assert_near(frame * Vec3::Z, along(Vec3::Z), 1e-2);
    }

    // At the pyramid, on the equator half a lap round: east (+x) is +z on the globe, south (+z)
    // is −y, and up is −x. Flying north-east, level, at 10 m/s goes up the globe and along +z.
    let pyramid = globe.to_orbit(landmark("Far-side pyramid"));
    let frame = globe.ground_frame(pyramid, 256.5);
    let north_east = Vec3::new(1.0, 0.0, -1.0) * FRAC_1_SQRT_2 * 10.0;
    assert_near(
        frame * north_east,
        Vec3::new(0.0, 1.0, 1.0) * FRAC_1_SQRT_2 * 10.0,
        0.05,
    );

    // At the north pole the fallback's longitude names east: along x = 0, east is −z, and south,
    // away from the pole down that line of longitude, is +x.
    let pole = Vec3::new(0.0, globe.radius(), 0.0);
    let frame = globe.ground_frame(pole, 0.0);
    assert_near(frame * Vec3::X, Vec3::NEG_Z, 1e-5);
    assert_near(frame * Vec3::Z, Vec3::X, 1e-5);
    assert_near(frame * Vec3::Y, Vec3::Y, 1e-5);
    // Every frame is a rotation: lengths and angles hold, so a heading turned onto the globe
    // and back is the heading it was.
    let heading = Quat::from_rotation_y(0.7) * Quat::from_rotation_x(-0.3);
    let frame = globe.ground_frame(globe.to_orbit(Vec3::new(37.0, 5.0, 300.0)), 37.0);
    let back = frame.inverse() * (frame * heading);
    assert!(back.angle_between(heading) < 1e-3);
}
