//! Material recipes. Models should pick from here so that, say, every painted
//! steel surface reacts to light in the same way.

use pf_scene::{Material, Shading, TextureId};

/// Linear RGB from an sRGB `0xRRGGBB` literal.
pub fn srgb(hex: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| {
        let c = ((hex >> shift) & 255) as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    })
}

fn metal(texture: TextureId, hex: u32, roughness: f32) -> Material {
    Material {
        texture,
        tint: srgb(hex),
        metallic: 1.0,
        roughness,
        ..Material::default()
    }
}

/// Brushed or turned steel: shafts, plates, fasteners.
pub fn steel() -> Material {
    metal(TextureId::MetalBrushed, 0xD6D9DE, 0.85)
}

/// Darker, blued steel: springs, chains, bearing blocks.
pub fn dark_steel() -> Material {
    metal(TextureId::MetalBrushed, 0x6E737C, 1.0)
}

/// Mirror-like plating.
pub fn chrome() -> Material {
    metal(TextureId::Smooth, 0xE8EAEE, 0.35)
}

pub fn brass() -> Material {
    metal(TextureId::MetalBrushed, 0xE6BE64, 0.7)
}

pub fn copper() -> Material {
    metal(TextureId::Smooth, 0xE08F66, 0.75)
}

/// Rough, dark castings: bases and counterweights.
pub fn cast_iron() -> Material {
    Material {
        texture: TextureId::MetalWorn,
        tint: srgb(0x5F6468),
        metallic: 0.6,
        uv_scale: 1.5,
        ..Material::default()
    }
}

/// Glossy machine paint over metal.
pub fn enamel(hex: u32) -> Material {
    Material {
        texture: TextureId::Enamel,
        tint: srgb(hex),
        roughness: 0.9,
        normal_strength: 0.55,
        clearcoat: 0.5,
        uv_scale: 1.5,
        ..Material::default()
    }
}

/// Moulded plastic, slightly glossy.
pub fn plastic(hex: u32) -> Material {
    Material {
        tint: srgb(hex),
        roughness: 1.3f32.min(1.0),
        ..Material::default()
    }
}

/// Highly polished resin or lacquer.
pub fn lacquer(hex: u32) -> Material {
    Material {
        tint: srgb(hex),
        roughness: 0.6,
        clearcoat: 1.0,
        ..Material::default()
    }
}

pub fn rubber(hex: u32) -> Material {
    Material {
        texture: TextureId::Rubber,
        tint: srgb(hex),
        uv_scale: 2.0,
        ..Material::default()
    }
}

/// Plain matte rubber or dark plastic without ribs.
pub fn matte(hex: u32) -> Material {
    Material {
        texture: TextureId::Plaster,
        tint: srgb(hex),
        uv_scale: 2.0,
        ..Material::default()
    }
}

/// Natural fibre rope; the strands themselves are modelled.
pub fn rope(hex: u32) -> Material {
    Material {
        texture: TextureId::Rope,
        tint: srgb(hex),
        uv_scale: 8.0,
        ..Material::default()
    }
}

/// Glossy cable sheath that lights up a little when the instance glows.
pub fn cable(hex: u32) -> Material {
    let tint = srgb(hex);
    Material {
        tint,
        emissive: [tint[0] * 1.6 + 0.2, tint[1] * 1.6 + 0.08, tint[2] * 1.6],
        roughness: 0.7,
        clearcoat: 0.6,
        ..Material::default()
    }
}

/// Light varnished timber.
pub fn wood() -> Material {
    Material {
        texture: TextureId::WoodLight,
        clearcoat: 0.25,
        ..Material::default()
    }
}

/// Dark stained timber.
pub fn dark_wood() -> Material {
    Material {
        texture: TextureId::WoodDark,
        clearcoat: 0.15,
        ..Material::default()
    }
}

pub fn felt(hex: u32) -> Material {
    Material {
        texture: TextureId::Felt,
        tint: srgb(hex),
        uv_scale: 2.0,
        ..Material::default()
    }
}

/// Clear or tinted glass; `alpha` is the opacity looking straight at it.
pub fn glass(hex: u32, alpha: f32) -> Material {
    Material {
        shading: Shading::Glass,
        tint: srgb(hex),
        alpha,
        roughness: 0.12,
        clearcoat: 1.0,
        ..Material::default()
    }
}

/// Lens or indicator that shines with `strength` when the instance glows.
pub fn lamp(hex: u32, strength: f32) -> Material {
    let tint = srgb(hex);
    Material {
        tint: tint.map(|c| 0.15 + 0.6 * c),
        emissive: tint.map(|c| c * strength),
        roughness: 0.3,
        clearcoat: 1.0,
        ..Material::default()
    }
}
