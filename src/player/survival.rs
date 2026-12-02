//! The Survival player's side of breathing and body heat
//! (`docs/plans/35-survival-physiology.md`).
//!
//! While the World runs, the player tells the simulation which Cells their body touches
//! ([`body_contacts`]): the Cell at their eyes, which they breathe from, the Cells their box is
//! in, and the Cells under their feet while they stand. The simulation does the rest after each
//! Tick, and reports the body in [`SimReport::survival`]. When it reports a death, the player
//! returns to the spawn once, held there until the Chunks around it load, and their contacts
//! start again for the new life.

use bevy::prelude::*;
use sim::{BodyContact, BodyContacts, CellPos};

use super::movement::{BODY_SIZE, Body, MoveMode};
use super::{AwaitingSpawn, Player, TapRun, feet_in};
use crate::saves::GameMode;
use crate::sim_bridge::{SimBridge, SimCommand, SimFocus, SimReport};

/// Which life the player is living in Survival: the number of deaths the simulation had reported
/// as it began. Each World's player starts their first life, as the simulation does.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Life {
    pub number: u32,
    /// The contacts last sent for this life.
    sent: Option<BodyContacts>,
}

/// The Cells `body` touches: the Cell at its eyes; every Cell its box is in, with the share of
/// the box in each; and, while it stands, each Cell under its soles, with the share of its
/// footprint on each. The shares of each kind add up to 1.
pub fn body_contacts(body: &Body) -> BodyContacts {
    let aabb = body.aabb();
    let footprint = BODY_SIZE.x * BODY_SIZE.z;
    let volume = footprint * BODY_SIZE.y;
    // The Cells from `lo` up to `hi` along one axis, and how far into each the span reaches.
    let cells = |lo: f32, hi: f32| {
        let first = lo.floor() as i32;
        (first..=(hi.ceil() as i32 - 1).max(first)).map(move |cell| {
            let reach = hi.min(cell as f32 + 1.0) - lo.max(cell as f32);
            (cell, reach.max(0.0))
        })
    };
    // A standing body's soles rest on the top of the Cells just below its feet.
    let standing_on =
        (body.grounded && body.mode == MoveMode::Walk).then(|| body.feet.y.round() as i32 - 1);
    let (min, max) = (aabb.min, aabb.max);
    let mut immersed = Vec::new();
    let mut support = Vec::new();
    for (x, along_x) in cells(min.x, max.x) {
        for (z, along_z) in cells(min.z, max.z) {
            let across = along_x * along_z;
            if across <= 0.0 {
                continue;
            }
            for (y, along_y) in cells(min.y, max.y) {
                let share = across * along_y / volume;
                if share > 0.0 {
                    immersed.push(BodyContact::new(CellPos::new(x, y, z), share));
                }
            }
            if let Some(y) = standing_on {
                support.push(BodyContact::new(CellPos::new(x, y, z), across / footprint));
            }
        }
    }
    let eyes = body.eyes().floor().as_ivec3();
    BodyContacts {
        head: CellPos::new(eyes.x, eyes.y, eyes.z),
        immersed,
        support,
    }
}

/// Returns the player to the spawn once for each death the simulation reports, standing, at rest,
/// facing as they were, and holds them there until the Chunks around it load. The focus goes with
/// them, so those Chunks do load.
pub(super) fn return_after_death(
    report: Res<SimReport>,
    mut focus: ResMut<SimFocus>,
    mut commands: Commands,
    player: Single<(Entity, &mut Player, &mut Life, &mut Transform, &mut TapRun)>,
) {
    let Some(survival) = report.survival else {
        return;
    };
    let (entity, mut player, mut life, mut transform, mut run) = player.into_inner();
    if survival.life == life.number {
        return;
    }
    *life = Life {
        number: survival.life,
        sent: None,
    };
    let spawn = survival.spawn;
    **player = Body::standing_at(feet_in(spawn));
    transform.translation = player.eyes();
    run.stop();
    focus.set_if_neq(SimFocus(spawn));
    commands.entity(entity).insert(AwaitingSpawn::AsSaved);
    info!(
        "the player returned to ({}, {}, {}) after dying",
        spawn.x, spawn.y, spawn.z
    );
}

/// In Survival, sends the simulation the Cells the player's body touches whenever they change.
/// Runs after the focus is sent, so the Active Region has followed the player by the time the
/// simulation reads them.
pub(super) fn send_body_contacts(
    mode: Res<GameMode>,
    bridge: Res<SimBridge>,
    player: Single<(&Player, &mut Life), Without<AwaitingSpawn>>,
) {
    if *mode != GameMode::Survival {
        return;
    }
    let (player, mut life) = player.into_inner();
    let contacts = body_contacts(player);
    if life.sent.as_ref() != Some(&contacts) {
        bridge.send(SimCommand::Body {
            life: life.number,
            contacts: contacts.clone(),
        });
        life.sent = Some(contacts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shares(contacts: &[BodyContact]) -> Vec<(CellPos, f32)> {
        contacts.iter().map(|c| (c.pos, c.share)).collect()
    }

    #[track_caller]
    fn assert_shares(actual: &[BodyContact], expected: &[(CellPos, f32)]) {
        let actual = shares(actual);
        assert_eq!(actual.len(), expected.len(), "{actual:?}");
        for ((pos, share), (want_pos, want)) in actual.iter().zip(expected) {
            assert_eq!(pos, want_pos, "{actual:?}");
            assert!((share - want).abs() < 1e-5, "{actual:?}");
        }
    }

    #[test]
    fn a_body_standing_in_the_middle_of_a_cell_touches_one_column() {
        let body = Body {
            grounded: true,
            ..Body::standing_at(Vec3::new(4.5, 7.0, -2.5))
        };
        let contacts = body_contacts(&body);
        // Eyes at 7 + 1.62 m.
        assert_eq!(contacts.head, CellPos::new(4, 8, -3));
        // 1 m of the 1.8 m body in its feet Cell, 0.8 m in the Cell above.
        assert_shares(
            &contacts.immersed,
            &[
                (CellPos::new(4, 7, -3), 1.0 / 1.8),
                (CellPos::new(4, 8, -3), 0.8 / 1.8),
            ],
        );
        assert_shares(&contacts.support, &[(CellPos::new(4, 6, -3), 1.0)]);
    }

    #[test]
    fn a_body_astride_a_corner_shares_out_its_contacts() {
        // The 0.6 m box reaches 0.2 m past x = 5 and 0.1 m past z = 0, in mid-air.
        let body = Body::standing_at(Vec3::new(4.9, 3.5, 0.2));
        let contacts = body_contacts(&body);
        assert!(
            contacts.support.is_empty(),
            "a falling body stands on nothing"
        );
        // Along x 0.4 + 0.2 m, along z 0.1 + 0.5 m, along y 0.5 + 1 + 0.3 m: 12 Cells.
        assert_eq!(contacts.immersed.len(), 12);
        let total: f32 = contacts.immersed.iter().map(|c| c.share).sum();
        assert!((total - 1.0).abs() < 1e-5);
        let in_cell = |pos: CellPos| {
            let found = contacts.immersed.iter().find(|c| c.pos == pos);
            found.expect("touched").share
        };
        // 0.4 × 0.5 × 1 m³ of the 0.648 m³ body.
        assert!((in_cell(CellPos::new(4, 4, 0)) - 0.2 / 0.648).abs() < 1e-5);
    }
}
