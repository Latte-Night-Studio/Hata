//! The block atlas: Minecraft's block textures, 16 × 16 each, as the layers of one texture
//! array, with their smaller mip levels made here. The pixels come from the user's jar while
//! Hata runs (`crate::textures`); nothing of them is stored in the repository.

/// The side of a block texture, in pixels.
pub const TEXTURE_SIZE: u32 = 16;
/// Layers a device must allow at least (WebGPU's `maxTextureArrayLayers`); the atlas keeps to it.
pub const MAX_LAYERS: usize = 256;

/// Textures in layers, RGBA sRGB.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Atlas {
    layers: Vec<Vec<u8>>,
}

impl Atlas {
    /// Add a 16 × 16 RGBA texture; its layer, or `None` when the atlas is full or the pixels are
    /// not 16 × 16.
    pub fn push(&mut self, pixels: Vec<u8>) -> Option<u16> {
        let full = (TEXTURE_SIZE * TEXTURE_SIZE * 4) as usize;
        if pixels.len() != full || self.layers.len() >= MAX_LAYERS {
            return None;
        }
        self.layers.push(pixels);
        Some((self.layers.len() - 1) as u16)
    }

    pub fn len(&self) -> usize {
        self.layers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    pub fn layer(&self, i: usize) -> &[u8] {
        &self.layers[i]
    }

    /// The mip levels of one layer, largest first: 16, 8, 4, 2, 1 pixels a side, each pixel the
    /// mean of the four under it.
    pub fn mips(&self, i: usize) -> Vec<Vec<u8>> {
        let mut levels = vec![self.layers[i].clone()];
        let mut side = TEXTURE_SIZE as usize;
        while side > 1 {
            let prev = levels.last().expect("one level at least");
            let half = side / 2;
            let mut next = vec![0u8; half * half * 4];
            for y in 0..half {
                for x in 0..half {
                    for c in 0..4 {
                        let at = |dx: usize, dy: usize| {
                            prev[((2 * y + dy) * side + 2 * x + dx) * 4 + c] as u32
                        };
                        let sum = at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1);
                        next[(y * half + x) * 4 + c] = ((sum + 2) / 4) as u8;
                    }
                }
            }
            levels.push(next);
            side = half;
        }
        levels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mips_halve_down_to_one_pixel_and_average() {
        let mut atlas = Atlas::default();
        // Left half black, right half white.
        let pixels: Vec<u8> = (0..16 * 16)
            .flat_map(|i| {
                let v = if i % 16 < 8 { 0 } else { 255 };
                [v, v, v, 255]
            })
            .collect();
        assert_eq!(atlas.push(pixels), Some(0));
        let mips = atlas.mips(0);
        assert_eq!(
            mips.iter().map(Vec::len).collect::<Vec<_>>(),
            vec![1024, 256, 64, 16, 4]
        );
        assert_eq!(&mips[1][0..4], &[0, 0, 0, 255]);
        assert_eq!(&mips[4][0..4], &[128, 128, 128, 255]);
        assert_eq!(atlas.push(vec![0; 3]), None, "not 16 × 16");
    }
}
