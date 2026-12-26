//! Software implementation of the quad semantics described in
//! `pf_scene::ui`, for looking at the interface without a GPU.

use pf_scene::ui::{FONT_ATLAS_SIZE, UiFrame, UiQuad, UiTexture};

pub struct Raster {
    w: u32,
    h: u32,
    pixels: Vec<[f32; 3]>,
    atlas: Vec<u8>,
}

impl Raster {
    pub fn new(w: u32, h: u32) -> Self {
        let atlas = vec![0; (FONT_ATLAS_SIZE * FONT_ATLAS_SIZE) as usize];
        Self {
            w,
            h,
            pixels: vec![[0.0; 3]; (w * h) as usize],
            atlas,
        }
    }

    pub fn upload(&mut self, frame: &UiFrame) {
        for u in &frame.atlas_updates {
            for (row, line) in u.pixels.chunks_exact(u.w as usize).enumerate() {
                let start = (u.y as usize + row) * FONT_ATLAS_SIZE as usize + u.x as usize;
                self.atlas[start..start + line.len()].copy_from_slice(line);
            }
        }
    }

    /// Stand-in for the 3D scene: a lit wooden wall with some depth to it.
    pub fn background(&mut self) {
        for y in 0..self.h {
            for x in 0..self.w {
                let (u, v) = (x as f32 / self.w as f32, y as f32 / self.h as f32);
                let plank = (v * 7.0).floor();
                let edge = ((v * 7.0).fract() - 0.5).abs() * 2.0;
                let grain = ((u * 9.0 + plank * 3.7).sin() * 4.0 + v * 240.0).sin() * 0.018
                    + ((u * 31.0 + plank).sin() + v * 700.0).sin() * 0.012;
                let light = 1.05 - ((u - 0.4).powi(2) * 1.6 + (v - 0.25).powi(2) * 1.3);
                let groove = if edge > 0.975 { 0.45 } else { 1.0 };
                let tone = (0.52 + 0.05 * (plank * 2.3).sin() + grain) * light * groove;
                let px = [tone * 1.02, tone * 0.76, tone * 0.52];
                self.pixels[(y * self.w + x) as usize] = px.map(|c| c.clamp(0.0, 1.0));
            }
        }
    }

    pub fn draw(&mut self, frame: &UiFrame) {
        for batch in &frame.batches {
            let clip = match batch.clip {
                Some(c) => [c.x, c.y, c.x + c.w, c.y + c.h],
                None => [0, 0, self.w as i32, self.h as i32],
            };
            let first = batch.first_quad as usize;
            for quad in &frame.quads[first..first + batch.quad_count as usize] {
                self.quad(quad, clip);
            }
        }
    }

    fn quad(&mut self, q: &UiQuad, clip: [i32; 4]) {
        let [x, y, w, h] = q.rect;
        let (cx, cy) = (x + w * 0.5, y + h * 0.5);
        let (sin, cos) = q.rotation.sin_cos();
        let ex = (w * cos.abs() + h * sin.abs()) * 0.5 + 1.0;
        let ey = (w * sin.abs() + h * cos.abs()) * 0.5 + 1.0;
        let x0 = ((cx - ex).floor() as i32).max(clip[0]).max(0);
        let y0 = ((cy - ey).floor() as i32).max(clip[1]).max(0);
        let x1 = ((cx + ex).ceil() as i32).min(clip[2]).min(self.w as i32);
        let y1 = ((cy + ey).ceil() as i32).min(clip[3]).min(self.h as i32);
        for py in y0..y1 {
            for px in x0..x1 {
                let (dx, dy) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
                let (lx, ly) = (dx * cos + dy * sin, dy * cos - dx * sin);
                let t = (ly / h + 0.5).clamp(0.0, 1.0);
                let mut c = lerp(q.color, q.color2, t);
                let coverage = if q.texture == UiTexture::Solid as u32 {
                    let r = q.radius.min(w * 0.5).min(h * 0.5);
                    let (qx, qy) = (lx.abs() - w * 0.5 + r, ly.abs() - h * 0.5 + r);
                    let outside = qx.max(0.0).hypot(qy.max(0.0));
                    let d = outside + qx.max(qy).min(0.0) - r;
                    if q.border > 0.0 {
                        c = lerp(c, q.border_color, (d + q.border + 0.5).clamp(0.0, 1.0));
                    }
                    if q.softness > 0.0 {
                        let s = (-d / q.softness).clamp(0.0, 1.0);
                        s * s * (3.0 - 2.0 * s)
                    } else {
                        (0.5 - d).clamp(0.0, 1.0)
                    }
                } else {
                    let (u, v) = (lx / w + 0.5, ly / h + 0.5);
                    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                        continue;
                    }
                    if q.texture == UiTexture::Font as u32 {
                        self.sample(
                            q.uv[0] + (q.uv[2] - q.uv[0]) * u,
                            q.uv[1] + (q.uv[3] - q.uv[1]) * v,
                        )
                    } else {
                        let cell =
                            (q.uv[0] * 8.0).round() as u32 + (q.uv[1] * 8.0).round() as u32 * 8;
                        let picture = picture(cell, u, v);
                        c = [
                            c[0] * picture[0],
                            c[1] * picture[1],
                            c[2] * picture[2],
                            c[3] * picture[3],
                        ];
                        1.0
                    }
                };
                let a = c[3] * coverage;
                let dst = &mut self.pixels[(py as u32 * self.w + px as u32) as usize];
                for (d, s) in dst.iter_mut().zip(c) {
                    *d += (s - *d) * a;
                }
            }
        }
    }

    fn sample(&self, u: f32, v: f32) -> f32 {
        let size = FONT_ATLAS_SIZE as usize;
        let (x, y) = (u * size as f32 - 0.5, v * size as f32 - 0.5);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let at = |dx: usize, dy: usize| {
            let x = (x.floor().max(0.0) as usize + dx).min(size - 1);
            let y = (y.floor().max(0.0) as usize + dy).min(size - 1);
            f32::from(self.atlas[y * size + x]) / 255.0
        };
        let top = at(0, 0) * (1.0 - fx) + at(1, 0) * fx;
        let bottom = at(0, 1) * (1.0 - fx) + at(1, 1) * fx;
        top * (1.0 - fy) + bottom * fy
    }

    pub fn save(&self, path: &std::path::Path) -> anyhow::Result<()> {
        let bytes = self
            .pixels
            .iter()
            .flatten()
            .map(|c| (c * 255.0 + 0.5) as u8)
            .collect();
        let image = image::RgbImage::from_raw(self.w, self.h, bytes)
            .ok_or_else(|| anyhow::anyhow!("size mismatch"))?;
        Ok(image.save(path)?)
    }
}

/// Stand-in for the rendered part pictures: shaded balls, boxes and planks.
fn picture(index: u32, u: f32, v: f32) -> [f32; 4] {
    let hue = index as f32 * 0.9;
    let base = [
        0.55 + 0.35 * hue.sin(),
        0.5 + 0.3 * (hue + 2.0).sin(),
        0.45 + 0.35 * (hue + 4.0).sin(),
    ];
    let (x, y) = (u * 2.0 - 1.0, v * 2.0 - 1.0);
    let (d, light) = match index % 3 {
        0 => {
            let r = x.hypot(y);
            let z = (1.0 - (r / 0.78).powi(2)).max(0.0).sqrt();
            (r - 0.78, (0.25 - 0.45 * x - 0.65 * y + 0.55 * z).max(0.08))
        }
        1 => (x.abs().max(y.abs()) - 0.62, 0.95 - 0.45 * v - 0.15 * u),
        _ => {
            let (rx, ry) = (x * 0.94 + y * 0.34, y * 0.94 - x * 0.34);
            ((rx.abs() - 0.86).max(ry.abs() - 0.2), 0.85 - ry * 1.4)
        }
    };
    let c = base.map(|c| (c * light * 1.35).clamp(0.0, 1.0));
    [c[0], c[1], c[2], (0.5 - d * 40.0).clamp(0.0, 1.0)]
}

fn lerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
