//! One module per part model, plus the registry that ties them to the
//! catalogue.

mod balloon;
mod balls;
mod basket;
mod beam;
mod bell;
mod bricks;
mod bucket;
mod candle;
mod cannon;
mod cat;
mod common;
mod conveyor;
mod crates;
mod dynamite;
mod electrics;
mod electromagnet;
mod fan;
mod fire;
mod flashlight;
mod gears;
mod generator;
mod glove;
mod hamster;
mod lamp;
mod lift;
mod magnifier;
mod mirror;
mod motor;
mod mouse;
mod pipes;
mod rigging;
mod rocket;
mod scissors;
mod seesaw;
mod solar;
mod tacks;
mod timber;
mod timer;
mod trampoline;
mod windmill;

pub use gears::teeth;

use crate::model::{Library, Mesh, PartModel, Stage};
use pf_core::PartKind;
use pf_scene::AssetSource;

/// Creates the model of a part. The few that come from files look simpler
/// without `assets`.
pub fn build(
    kind: PartKind,
    library: &mut Library,
    assets: Option<&dyn AssetSource>,
) -> Box<dyn PartModel> {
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
        HamsterWheel => Box::new(hamster::HamsterWheel::build(library, assets)),
        Windmill => Box::new(windmill::Windmill::build(library)),
        Generator => Box::new(generator::Generator::build(library)),
        Outlet => Box::new(electrics::Outlet::build(library)),
        Switch => Box::new(electrics::Switch::build(library)),
        Button => Box::new(electrics::Button::build(library)),
        Candle => Box::new(candle::Candle::build(library)),
        Dynamite => Box::new(dynamite::Dynamite::build(library)),
        Rocket => Box::new(rocket::Rocket::build(library)),
        Cannon => Box::new(cannon::Cannon::build(library)),
        SolarPanel => Box::new(solar::SolarPanel::build(library)),
        Fan => Box::new(fan::Fan::build(library)),
        Lamp => Box::new(lamp::Lamp::build(library)),
        Flashlight => Box::new(flashlight::Flashlight::build(library)),
        Magnifier => Box::new(magnifier::Magnifier::build(library)),
        Hook => Box::new(rigging::hook(library)),
        Pulley => Box::new(rigging::Pulley::build(library)),
        Bucket => Box::new(bucket::bucket(library)),
        Weight => Box::new(rigging::weight(library)),
        Scissors => Box::new(scissors::Scissors::build(library)),
        BoxingGlove => Box::new(glove::BoxingGlove::build(library, assets)),
        Tacks => Box::new(tacks::tacks(library)),
        Domino => Box::new(crates::domino(library)),
        Crate => Box::new(crates::wooden_crate(library)),
        ToyMouse => Box::new(mouse::ToyMouse::build(library)),
        Bell => Box::new(bell::Bell::build(library)),
        Basket => Box::new(basket::basket(library)),
        Lift => Box::new(lift::Lift::build(library)),
        Mirror => Box::new(mirror::Mirror::build(library)),
        Electromagnet => Box::new(electromagnet::Electromagnet::build(library)),
        Timer => Box::new(timer::Timer::build(library)),
        RobotCat => Box::new(cat::RobotCat::build(library, assets)),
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
