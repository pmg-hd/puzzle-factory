//! Neutral stand-in for kinds without a model of their own.

use super::{ByLength, PartModel, Stage};
use crate::kit::MeshBuilder;
use crate::materials;
use crate::model::Library;
use glam::Vec3;
use pf_core::PartKind;

pub struct Block(ByLength);

impl Block {
    pub fn build(kind: PartKind, library: &mut Library) -> Self {
        let height = kind.def().size.y;
        Self(ByLength::build(kind, library, |library, length| {
            library.mesh(|b: &mut MeshBuilder| {
                let depth = (length.min(height)).clamp(0.3, 0.8);
                b.material(materials::plastic(0xB8B4AC));
                b.rounded_box(Vec3::new(length, height, depth), 0.04, 2);
            })
        }))
    }
}

impl PartModel for Block {
    fn emit(&self, stage: &mut Stage) {
        self.0.emit(stage);
    }
}
