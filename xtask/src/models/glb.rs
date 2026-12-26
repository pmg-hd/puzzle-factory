//! Reader for the one kind of binary glTF file the decoration comes in: a
//! single indexed mesh with one metallic-roughness material and its textures
//! inside the file.

use anyhow::{Context, Result, bail, ensure};
use glam::{Vec2, Vec3};
use image::RgbImage;
use serde_json::Value;
use std::path::Path;

/// A detailed model as it was made.
pub struct Source {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    pub triangles: Vec<[u32; 3]>,
    /// sRGB.
    pub base: RgbImage,
    /// Roughness in green, metalness in blue.
    pub surface: RgbImage,
    /// Tangent space, green pointing up in the image.
    pub normal: RgbImage,
}

const FLOAT: u64 = 5126;
const UNSIGNED_INT: u64 = 5125;

pub fn read(path: &Path) -> Result<Source> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    parse(&bytes).with_context(|| format!("cannot use {}", path.display()))
}

fn parse(bytes: &[u8]) -> Result<Source> {
    ensure!(bytes.starts_with(b"glTF"), "this is not a binary glTF file");
    let (json, rest) = chunk(bytes.get(12..).context("no content")?, b"JSON")?;
    let (data, _) = chunk(rest, b"BIN\0")?;
    let json: Value = serde_json::from_slice(json)?;
    let file = File { json, data };

    for node in file.json["nodes"].as_array().into_iter().flatten() {
        let moved = ["translation", "rotation", "scale"]
            .iter()
            .any(|key| !node[key].is_null());
        let identity = node["matrix"].as_array().is_none_or(|m| {
            m.iter()
                .enumerate()
                .all(|(i, v)| v.as_f64() == Some(if i % 5 == 0 { 1.0 } else { 0.0 }))
        });
        ensure!(
            identity && !moved,
            "nodes with a transform are not supported"
        );
    }
    let meshes = file.json["meshes"].as_array().context("no meshes")?;
    let [mesh] = meshes.as_slice() else {
        bail!("expected one mesh instead of {}", meshes.len());
    };
    let primitives = mesh["primitives"].as_array().context("no primitives")?;
    let [primitive] = primitives.as_slice() else {
        bail!("expected one primitive instead of {}", primitives.len());
    };
    let attribute = |name: &str, kind: &str, size: usize| -> Result<Vec<f32>> {
        let bytes = file
            .accessor(&primitive["attributes"][name], FLOAT, kind, size)
            .with_context(|| format!("no usable {name}"))?;
        Ok(words(bytes).map(f32::from_le_bytes).collect())
    };
    let vec3 = |values: Vec<f32>| -> Vec<Vec3> {
        let (vectors, _) = values.as_chunks::<3>();
        vectors.iter().map(|&v| v.into()).collect()
    };
    let positions = vec3(attribute("POSITION", "VEC3", 12)?);
    let normals = vec3(attribute("NORMAL", "VEC3", 12)?);
    let uvs: Vec<Vec2> = attribute("TEXCOORD_0", "VEC2", 8)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&v| v.into())
        .collect();
    ensure!(
        normals.len() == positions.len() && uvs.len() == positions.len(),
        "the attributes differ in length"
    );
    ensure!(
        positions.iter().all(|p| p.is_finite()),
        "a position is not finite"
    );
    let indices: Vec<u32> = words(
        file.accessor(&primitive["indices"], UNSIGNED_INT, "SCALAR", 4)
            .context("no usable indices")?,
    )
    .map(u32::from_le_bytes)
    .collect();
    ensure!(
        indices.iter().all(|&i| (i as usize) < positions.len()),
        "an index is out of range"
    );
    let material = &file.json["materials"][index(&primitive["material"])?];
    let metallic = &material["pbrMetallicRoughness"];
    Ok(Source {
        base: file.image(&metallic["baseColorTexture"])?,
        surface: file.image(&metallic["metallicRoughnessTexture"])?,
        normal: file.image(&material["normalTexture"])?,
        positions,
        normals,
        uvs,
        triangles: indices.as_chunks::<3>().0.to_vec(),
    })
}

fn words(bytes: &[u8]) -> impl Iterator<Item = [u8; 4]> + '_ {
    bytes.as_chunks::<4>().0.iter().copied()
}

/// Splits off a chunk of the given type.
fn chunk<'a>(bytes: &'a [u8], kind: &[u8; 4]) -> Result<(&'a [u8], &'a [u8])> {
    let (head, rest) = bytes.split_at_checked(8).context("a chunk is missing")?;
    ensure!(&head[4..] == kind, "the chunks are in an unusual order");
    let length = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
    rest.split_at_checked(length).context("the file is cut off")
}

fn index(value: &Value) -> Result<usize> {
    Ok(value.as_u64().context("a reference is missing")? as usize)
}

struct File<'a> {
    json: Value,
    data: &'a [u8],
}

impl<'a> File<'a> {
    fn view(&self, view: &Value) -> Result<&'a [u8]> {
        let view = &self.json["bufferViews"][index(view)?];
        ensure!(view["byteStride"].is_null(), "interleaved data");
        let start = view["byteOffset"].as_u64().unwrap_or(0) as usize;
        let length = index(&view["byteLength"])?;
        let end = start.checked_add(length).context("too large")?;
        self.data.get(start..end).context("a view is out of range")
    }

    fn accessor(
        &self,
        accessor: &Value,
        component: u64,
        kind: &str,
        size: usize,
    ) -> Result<&'a [u8]> {
        let accessor = &self.json["accessors"][index(accessor)?];
        ensure!(
            accessor["componentType"].as_u64() == Some(component)
                && accessor["type"].as_str() == Some(kind),
            "unexpected type of data"
        );
        let start = accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
        let length = index(&accessor["count"])?
            .checked_mul(size)
            .context("too large")?;
        self.view(&accessor["bufferView"])?
            .get(start..)
            .and_then(|bytes| bytes.get(..length))
            .context("an accessor is out of range")
    }

    fn image(&self, texture: &Value) -> Result<RgbImage> {
        let texture = &self.json["textures"][index(&texture["index"])?];
        let image = &self.json["images"][index(&texture["source"])?];
        let bytes = self.view(&image["bufferView"])?;
        Ok(image::load_from_memory(bytes)
            .context("cannot decode a texture")?
            .into_rgb8())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_files_are_refused() {
        assert!(parse(b"").is_err());
        assert!(parse(b"glTF").is_err());
        assert!(parse(&[b"glTF".as_slice(), &[0xff; 40]].concat()).is_err());
        let json = br#"{"nodes":[{"scale":[2,2,2]}]}"#;
        let mut file = b"glTF\x02\0\0\0\0\0\0\0".to_vec();
        file.extend((json.len() as u32).to_le_bytes());
        file.extend(b"JSON");
        file.extend(json);
        file.extend(0u32.to_le_bytes());
        file.extend(b"BIN\0");
        let error = parse(&file).err().unwrap().to_string();
        assert!(error.contains("transform"), "{error}");
    }
}
