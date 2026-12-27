//! Lifts: a tray that goes up and down along a mast.

use super::event::SimEvent;
use super::physics::Surface;
use super::{DT, Sim};
use crate::math::approach;
use crate::shape;
use glam::Vec2;

/// Metres that the tray rises per radian of the shaft.
const WINCH: f32 = 0.3;
/// Speed at which it sinks when nothing turns the shaft.
const SINK_SPEED: f32 = 0.3;
/// Fastest movement, whatever gears are in front. Loads must not be thrown off.
const TOP_SPEED: f32 = 1.5;
/// Shafts that turn more slowly do not hold the tray any more.
const IDLE_SPEED: f32 = 0.1;
/// Change of the speed in m/s².
const ACCELERATION: f32 = 3.0;
/// Distance to the end over which the tray slows down, in seconds of its way.
const EASE: f32 = 0.12;
/// Seconds without progress until the tray gives up, and until it tries again.
const STALL_TIME: f32 = 0.25;
const PAUSE_TIME: f32 = 1.0;

impl Sim {
    /// Moves the tray. Clockwise lifts it, like a crank turned forward. Without a
    /// drive it sinks slowly and waits as long as something is below it.
    pub(super) fn run_lift(&mut self, index: usize, shaft: f32) {
        let part = &self.parts[index];
        let Some((tray, joint)) = part.bodies.tray else {
            return;
        };
        let travel = shape::lift_travel(part.placed.size().y);
        let height = part.pose.clamp(0.0, travel);
        let driven = shaft.abs() > IDLE_SPEED;
        let mut wanted = if driven {
            (-shaft * WINCH).clamp(-TOP_SPEED, TOP_SPEED)
        } else {
            -SINK_SPEED
        };
        let below = |tray| self.physics.touching_at(tray, Vec2::NEG_Y).next();
        if wanted < 0.0 && below(tray).is_some() {
            wanted = 0.0;
        }
        let moving = self.physics.body(tray).map_or(0.0, |b| b.linvel().y);
        let part = &mut self.parts[index];
        // Stuck below something: pause instead of pressing on.
        part.timer = (part.timer - DT).max(0.0);
        let stuck =
            part.pose_speed > 0.1 && moving < 0.3 * part.pose_speed && travel - height > 0.02;
        part.stalled = if stuck { part.stalled + DT } else { 0.0 };
        if part.stalled > STALL_TIME {
            (part.stalled, part.timer) = (0.0, PAUSE_TIME);
        }
        if wanted > 0.0 && part.timer > 0.0 {
            (wanted, part.pose_speed) = (0.0, 0.0);
        }
        let speed = approach(part.pose_speed, wanted, ACCELERATION * DT);
        let left = if speed > 0.0 { travel - height } else { height };
        part.pose_speed = speed.clamp(-left / EASE, left / EASE);
        part.power = approach(
            part.power,
            (moving.abs() / (WINCH * super::rotary::DRIVE_SPEED)).min(1.0),
            4.0 * DT,
        );
        // Arriving is worth a sound, but not every tremble at the end.
        let end = if travel - height < 0.02 {
            1
        } else if height < 0.02 {
            -1
        } else if travel - height > 0.1 && height > 0.1 {
            0
        } else {
            part.end
        };
        let arrived = end != part.end && end != 0;
        part.end = end;
        part.activated |= height > 0.1 && driven;
        let speed = part.pose_speed;
        if arrived {
            let mut place = shape::lift_rest(part.placed.size().y);
            place.y += height;
            self.events.push(SimEvent::LiftArrived {
                part: part.placed.id,
                pos: part.point(place),
                top: end > 0,
            });
        }
        self.surfaces[index] = Surface::Padded;
        self.physics.drive_tray(joint, speed);
    }
}
