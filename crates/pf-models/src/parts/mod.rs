//! One module per part model, plus the registry that ties them to the
//! catalogue.

mod balloon;
mod balls;
mod beam;
mod block;
mod bricks;
mod common;
mod conveyor;
mod electrics;
mod gears;
mod generator;
mod hamster;
mod motor;
mod pipes;
mod seesaw;
mod timber;
mod trampoline;
mod windmill;

pub use gears::teeth;

use crate::model::{Library, Mesh, PartModel, Stage};
use pf_core::PartKind;

/// Creates the model of a part.
pub fn build(kind: PartKind, library: &mut Library) -> Box<dyn PartModel> {
    use PartKind::*;
    match kind {
        BowlingBall => Box::new(balls::bowling_ball(library)),
        Basketball => Box::new(balls::basketball(library)),
        TennisBall => Box::new(balls::tennis_ball(library)),
        SteelBall => Box::new(balls::steel_ball(library)),
        Balloon => Box::new(balloon::Balloon::build(library)),
        WoodPlank => Box::new(timber::wood_plank(library)),
        BrickWall => Box::new(bricks::brick_wall(library)),
        SteelBeam => Box::new(beam::steel_beam(library)),
        Ramp => Box::new(timber::ramp(library)),
        Pipe => Box::new(pipes::pipe(library)),
        PipeElbow => Box::new(pipes::pipe_elbow(library)),
        Trampoline => Box::new(trampoline::Trampoline::build(library)),
        Seesaw => Box::new(seesaw::Seesaw::build(library)),
        Conveyor => Box::new(conveyor::Conveyor::build(library)),
        SmallGear => Box::new(gears::Gear::small(library)),
        LargeGear => Box::new(gears::Gear::large(library)),
        Motor => Box::new(motor::Motor::build(library)),
        HamsterWheel => Box::new(hamster::HamsterWheel::build(library)),
        Windmill => Box::new(windmill::Windmill::build(library)),
        Generator => Box::new(generator::Generator::build(library)),
        Outlet => Box::new(electrics::Outlet::build(library)),
        Switch => Box::new(electrics::Switch::build(library)),
        Button => Box::new(electrics::Button::build(library)),
        _ => Box::new(block::Block::build(kind, library)),
    }
}

/// A part that is a single rigid mesh.
pub struct Rigid(pub Mesh);

impl PartModel for Rigid {
    fn emit(&self, stage: &mut Stage) {
        stage.fixed(self.0);
    }
}

/// One mesh per allowed length of a resizable part.
pub struct ByLength(Vec<(f32, Mesh)>);

impl ByLength {
    /// Calls `build` for every length the catalogue allows.
    pub fn build(
        kind: PartKind,
        library: &mut Library,
        mut build: impl FnMut(&mut Library, f32) -> Mesh,
    ) -> Self {
        Self(
            lengths(kind)
                .map(|length| (length, build(library, length)))
                .collect(),
        )
    }

    /// The mesh for `length`, or the closest one.
    pub fn get(&self, length: f32) -> Mesh {
        let distance = |entry: &&(f32, Mesh)| (entry.0 - length).abs();
        self.0
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .expect("resizable parts have at least one length")
            .1
    }
}

impl PartModel for ByLength {
    fn emit(&self, stage: &mut Stage) {
        stage.fixed(self.get(stage.view.length));
    }
}

/// Every length the catalogue allows for a part.
pub fn lengths(kind: PartKind) -> impl Iterator<Item = f32> {
    let def = kind.def();
    let (min, step, count) = match def.resize {
        Some(r) => (
            r.min,
            r.step,
            ((r.max - r.min) / r.step).round() as usize + 1,
        ),
        None => (def.size.x, 0.0, 1),
    };
    (0..count).map(move |i| min + step * i as f32)
}
