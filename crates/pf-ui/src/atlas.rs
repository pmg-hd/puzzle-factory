//! Shelf-packed single-channel texture atlas with incremental uploads.

use pf_scene::ui::AtlasUpdate;

/// Location of an image inside the atlas, in texels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug)]
struct Shelf {
    y: u32,
    h: u32,
    /// First free column.
    x: u32,
    /// Columns below this one have been handed to the renderer.
    uploaded: u32,
}

/// Empty texels kept around every image so that bilinear filtering never picks
/// up a neighbour.
const PAD: u32 = 1;

pub struct Atlas {
    size: u32,
    pixels: Vec<u8>,
    shelves: Vec<Shelf>,
}

impl Atlas {
    pub fn new(size: u32) -> Self {
        Self {
            size,
            pixels: vec![0; (size * size) as usize],
            shelves: Vec::new(),
        }
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    /// Copies an image in. Returns `None` when there is no room.
    pub fn insert(&mut self, w: u32, h: u32, data: &[u8]) -> Option<Slot> {
        let (outer_w, outer_h) = (w + 2 * PAD, h + 2 * PAD);
        if w == 0 || h == 0 || data.len() < (w * h) as usize || outer_w > self.size {
            return None;
        }
        let index = self.find_shelf(outer_w, outer_h)?;
        let shelf = &mut self.shelves[index];
        let slot = Slot {
            x: shelf.x + PAD,
            y: shelf.y + PAD,
            w,
            h,
        };
        let (left, top, bottom) = (
            shelf.x as usize,
            shelf.y as usize,
            (shelf.y + outer_h) as usize,
        );
        shelf.x += outer_w;

        // Texels may hold stale data from before a reset, so the padding has
        // to be written as well.
        let stride = self.size as usize;
        for y in top..bottom {
            self.pixels[y * stride + left..][..outer_w as usize].fill(0);
        }
        for (row, line) in data.chunks_exact(w as usize).take(h as usize).enumerate() {
            let start = (slot.y as usize + row) * stride + slot.x as usize;
            self.pixels[start..start + w as usize].copy_from_slice(line);
        }
        Some(slot)
    }

    fn find_shelf(&mut self, w: u32, h: u32) -> Option<usize> {
        let fits = |s: &Shelf| s.h >= h && self.size - s.x >= w;
        let best = (0..self.shelves.len())
            .filter(|&i| fits(&self.shelves[i]))
            .min_by_key(|&i| self.shelves[i].h);
        // Opening a new shelf beats wasting more than a third of a tall one.
        if let Some(i) = best
            && self.shelves[i].h <= h + h / 2 + 2
        {
            return Some(i);
        }
        let y = self.used_height();
        let shelf_h = h.next_multiple_of(4).min(self.size.saturating_sub(y));
        if shelf_h >= h {
            self.shelves.push(Shelf {
                y,
                h: shelf_h,
                x: 0,
                uploaded: 0,
            });
            return Some(self.shelves.len() - 1);
        }
        best
    }

    fn used_height(&self) -> u32 {
        self.shelves.last().map_or(0, |s| s.y + s.h)
    }

    /// Fraction of the height that is taken.
    pub fn fill(&self) -> f32 {
        self.used_height() as f32 / self.size as f32
    }

    /// Forgets all images. Slots handed out before become invalid.
    pub fn reset(&mut self) {
        self.shelves.clear();
    }

    /// Marks everything as not uploaded, for a renderer that lost its texture.
    pub fn invalidate(&mut self) {
        for shelf in &mut self.shelves {
            shelf.uploaded = 0;
        }
    }

    /// Texels added since the last call, as at most one rectangle per shelf.
    pub fn take_updates(&mut self, out: &mut Vec<AtlasUpdate>) {
        let stride = self.size as usize;
        for shelf in &mut self.shelves {
            if shelf.uploaded == shelf.x {
                continue;
            }
            let (x, w) = (shelf.uploaded, shelf.x - shelf.uploaded);
            let mut pixels = Vec::with_capacity((w * shelf.h) as usize);
            for y in shelf.y..shelf.y + shelf.h {
                pixels.extend_from_slice(
                    &self.pixels[y as usize * stride + x as usize..][..w as usize],
                );
            }
            out.push(AtlasUpdate {
                x,
                y: shelf.y,
                w,
                h: shelf.h,
                pixels,
            });
            shelf.uploaded = shelf.x;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlaps(a: Slot, b: Slot) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    #[test]
    fn slots_do_not_overlap_and_overflow_is_reported() {
        let mut atlas = Atlas::new(128);
        let mut slots = Vec::new();
        for i in 0..1000 {
            let (w, h) = (5 + i % 11, 7 + i % 5);
            match atlas.insert(w, h, &vec![255; (w * h) as usize]) {
                Some(slot) => slots.push(slot),
                None => break,
            }
        }
        assert!(slots.len() > 50 && slots.len() < 1000, "{}", slots.len());
        for (i, &a) in slots.iter().enumerate() {
            assert!(a.x + a.w <= 128 && a.y + a.h <= 128);
            assert!(slots[i + 1..].iter().all(|&b| !overlaps(a, b)));
        }
        assert!(atlas.fill() > 0.9);
        atlas.reset();
        assert_eq!(atlas.fill(), 0.0);
        assert!(atlas.insert(8, 8, &[1; 64]).is_some());
    }

    #[test]
    fn rejects_images_that_can_never_fit() {
        let mut atlas = Atlas::new(64);
        assert_eq!(atlas.insert(100, 4, &[0; 400]), None);
        assert_eq!(atlas.insert(4, 100, &[0; 400]), None);
        assert_eq!(atlas.insert(0, 0, &[]), None);
        assert_eq!(atlas.insert(4, 4, &[0; 3]), None);
    }

    #[test]
    fn updates_are_incremental_and_clear_stale_texels() {
        let mut atlas = Atlas::new(64);
        let mut texture = vec![0u8; 64 * 64];
        let mut upload = |atlas: &mut Atlas| {
            let mut updates = Vec::new();
            atlas.take_updates(&mut updates);
            for u in &updates {
                for y in 0..u.h {
                    for x in 0..u.w {
                        texture[((u.y + y) * 64 + u.x + x) as usize] =
                            u.pixels[(y * u.w + x) as usize];
                    }
                }
            }
            (updates.len(), texture.clone())
        };
        atlas.insert(6, 6, &[200; 36]).unwrap();
        atlas.insert(6, 6, &[200; 36]).unwrap();
        assert_eq!(upload(&mut atlas).0, 1);
        assert_eq!(upload(&mut atlas).0, 0);
        atlas.reset();
        let slot = atlas.insert(3, 3, &[90; 9]).unwrap();
        let (count, texture) = upload(&mut atlas);
        assert_eq!(count, 1);
        assert_eq!(texture[(slot.y * 64 + slot.x) as usize], 90);
        // One texel to the right is padding and used to be covered by the first image.
        assert_eq!(texture[(slot.y * 64 + slot.x + slot.w) as usize], 0);
        atlas.invalidate();
        assert_eq!(upload(&mut atlas).0, 1);
    }
}
