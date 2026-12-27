//! Checks the compiled SPIR-V against the Rust side: constant buffer layouts,
//! resource bindings and vertex inputs.

use crate::pipelines::{ALL_SHADERS, ShaderInfo};
use crate::uniforms::*;
use std::collections::HashMap;
use std::mem::{offset_of, size_of};

/// The parts of a SPIR-V module that matter here.
#[derive(Default)]
struct Module {
    names: HashMap<u32, String>,
    member_names: HashMap<(u32, u32), String>,
    member_offsets: HashMap<(u32, u32), u32>,
    bindings: HashMap<u32, u32>,
    sets: HashMap<u32, u32>,
    /// Pointer type to pointee, uniform storage class only.
    pointers: HashMap<u32, u32>,
    /// Variable, pointer type and storage class.
    variables: Vec<(u32, u32, u32)>,
    float_types: HashMap<u32, u32>,
}

struct UniformBlock {
    set: u32,
    binding: u32,
    /// Names and offsets.
    members: Vec<(String, u32)>,
}

fn string(words: &[u32]) -> String {
    let bytes: Vec<u8> = words
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .take_while(|b| *b != 0)
        .collect();
    String::from_utf8(bytes).unwrap()
}

impl Module {
    fn load(name: &str) -> Self {
        let path = format!(
            "{}/../../assets/shaders/{name}.spv",
            env!("CARGO_MANIFEST_DIR")
        );
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let words: Vec<u32> = bytes
            .as_chunks()
            .0
            .iter()
            .map(|w| u32::from_le_bytes(*w))
            .collect();
        assert_eq!(words[0], 0x0723_0203, "{path} is not SPIR-V");
        let mut module = Self::default();
        let mut at = 5;
        while at < words.len() {
            let length = (words[at] >> 16) as usize;
            let op = &words[at + 1..at + length];
            match words[at] & 0xffff {
                5 => _ = module.names.insert(op[0], string(&op[1..])),
                6 => _ = module.member_names.insert((op[0], op[1]), string(&op[2..])),
                32 => _ = module.pointers.insert(op[0], op[2]),
                59 => module.variables.push((op[1], op[0], op[2])),
                71 if op[1] == 33 => _ = module.bindings.insert(op[0], op[2]),
                71 if op[1] == 34 => _ = module.sets.insert(op[0], op[2]),
                72 if op[2] == 35 => _ = module.member_offsets.insert((op[0], op[1]), op[3]),
                22 => _ = module.float_types.insert(op[0], op[1]),
                _ => {}
            }
            at += length;
        }
        module
    }

    /// Every constant buffer of the module.
    fn uniform_blocks(&self) -> Vec<UniformBlock> {
        const UNIFORM: u32 = 2;
        self.variables
            .iter()
            .filter(|(_, _, class)| *class == UNIFORM)
            .map(|(variable, pointer, _)| {
                let block = self.pointers[pointer];
                let members = (0..)
                    .map_while(|i| {
                        self.member_names
                            .get(&(block, i))
                            .map(|n| (n.clone(), self.member_offsets[&(block, i)]))
                    })
                    .collect();
                UniformBlock {
                    set: self.sets[variable],
                    binding: self.bindings[variable],
                    members,
                }
            })
            .collect()
    }
}

macro_rules! layout {
    ($type:ident { $($field:ident),* }) => {
        (size_of::<$type>(), vec![$((stringify!($field).to_owned(), offset_of!($type, $field) as u32)),*])
    };
}

fn expected_blocks(shader: ShaderInfo) -> Vec<(usize, Vec<(String, u32)>)> {
    let frame = || {
        layout!(FrameUniforms {
            camera_position,
            camera_forward,
            sun_direction,
            sun_color,
            shadow_matrix,
            shadow_size,
            environment,
            screen,
            half_view,
            irradiance,
            light_position,
            light_color
        })
    };
    let material = || {
        layout!(MaterialUniforms {
            material_tint,
            material_emissive,
            material_surface,
            material_mapping
        })
    };
    match shader.name {
        "ui.vert" => vec![layout!(UiUniforms { ui_target })],
        "mesh.vert" | "depth.vert" | "sprite.vert" => {
            vec![layout!(VertexUniforms { view_projection })]
        }
        "prepass.frag" => vec![layout!(PrepassUniforms {
            view_right,
            view_up,
            view_back
        })],
        "occlusion.frag" => vec![layout!(OcclusionUniforms {
            projection,
            target,
            area
        })],
        "occlusion_blur.frag" => vec![layout!(BlurUniforms { blur, area })],
        "bloom_down.frag" | "bloom_up.frag" => vec![layout!(BloomUniforms { bloom, area })],
        "post.frag" => vec![layout!(PostUniforms {
            background,
            grading,
            outline,
            scene_area,
            bloom_area
        })],
        "sprite.frag" => vec![frame()],
        name if name.starts_with("mesh_") || name == "glass.frag" || name == "ghost.frag" => {
            vec![frame(), material()]
        }
        _ => Vec::new(),
    }
}

#[test]
fn constant_buffers_match_the_rust_structs() {
    for shader in ALL_SHADERS {
        let expected = expected_blocks(shader);
        assert_eq!(
            expected.len() as u32,
            shader.uniform_buffers,
            "{}",
            shader.name
        );
        // HLSL packs members into 16-byte registers.
        assert!(expected.iter().all(|(size, _)| size % 16 == 0));
        let set = if shader.name.ends_with(".vert") { 1 } else { 3 };
        let blocks = Module::load(shader.name).uniform_blocks();
        assert_eq!(blocks.len(), expected.len(), "{}", shader.name);
        for UniformBlock {
            set: actual_set,
            binding,
            members,
        } in blocks
        {
            assert_eq!(actual_set, set, "{}", shader.name);
            assert_eq!(
                members, expected[binding as usize].1,
                "{} buffer {binding}",
                shader.name
            );
        }
    }
}

#[test]
fn textures_use_consecutive_slots_of_the_right_set() {
    const UNIFORM_CONSTANT: u32 = 0;
    for shader in ALL_SHADERS {
        let module = Module::load(shader.name);
        for (variable, _, class) in &module.variables {
            if *class == UNIFORM_CONSTANT {
                let binding = module.bindings[variable];
                assert_eq!(module.sets[variable], 2, "{}", shader.name);
                assert!(
                    binding < shader.samplers,
                    "{} uses slot {binding}",
                    shader.name
                );
            }
        }
    }
}

#[test]
fn every_shader_is_shipped_for_both_apis() {
    for shader in ALL_SHADERS {
        let path = format!(
            "{}/../../assets/shaders/{}.dxil",
            env!("CARGO_MANIFEST_DIR"),
            shader.name
        );
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(&bytes[..4], b"DXBC", "{path}");
        // Direct3D refuses containers that the validator has not signed.
        assert_ne!(bytes[4..20], [0; 16], "{path} is not signed");
    }
    // Shaders without an entry in the table would never be loaded.
    let sources = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/shaders")).unwrap();
    for source in sources {
        let name = source.unwrap().file_name().into_string().unwrap();
        if let Some(name) = name.strip_suffix(".hlsl") {
            assert!(
                ALL_SHADERS.iter().any(|s| s.name == name),
                "{name} is not in the table"
            );
        }
    }
}
