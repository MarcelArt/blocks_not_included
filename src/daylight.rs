//! Local solar time at a completed simulation Tick.
use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

pub const TICKS_PER_DAY: u64 = 6000;

#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaylightClock(u64);

impl Default for DaylightClock {
    fn default() -> Self {
        Self(2000) // 08:00
    }
}

impl DaylightClock {
    pub fn local_tick(self, tick: u64) -> u64 {
        (tick % TICKS_PER_DAY + self.0 % TICKS_PER_DAY) % TICKS_PER_DAY
    }

    pub fn set_local_tick(&mut self, tick: u64, local: u64) {
        self.0 = (local % TICKS_PER_DAY + TICKS_PER_DAY - tick % TICKS_PER_DAY) % TICKS_PER_DAY;
    }
}
