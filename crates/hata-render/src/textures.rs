//! Minecraft's look for the block view: each block state's look from the user's client jar
//! (`hata_mc`), its textures gathered into an [`Atlas`], and the [`Skin`] its parts wear. Without
//! a jar the view keeps its colours (`crate::blocks`).

use std::collections::HashMap;
use std::io::{Read, Seek};

use hata_mc::{AssetError, Assets, ClientJar};

use crate::Skin;
use crate::atlas::Atlas;

/// What one block state wears: a skin for its parts and, for a potted plant, the atlas layer
/// of its plant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub skin: Skin,
    pub plant: Option<u16>,
}

/// Block looks read from one jar, and the atlas of the textures they use so far.
pub struct Textures<R = std::fs::File> {
    assets: Assets<R>,
    atlas: Atlas,
    layers: HashMap<String, Option<u16>>,
    looks: HashMap<String, Option<Look>>,
}

impl Textures<std::fs::File> {
    pub fn open(jar: &ClientJar) -> Result<Self, AssetError> {
        Ok(Self::new(Assets::open(&jar.path)?))
    }
}

impl<R: Read + Seek> Textures<R> {
    pub fn new(assets: Assets<R>) -> Self {
        Textures {
            assets,
            atlas: Atlas::default(),
            layers: HashMap::new(),
            looks: HashMap::new(),
        }
    }

    /// The textures loaded so far. It grows as new block states are looked up; upload it again
    /// when its length changes.
    pub fn atlas(&self) -> &Atlas {
        &self.atlas
    }

    fn layer(&mut self, texture: &str) -> Option<u16> {
        if let Some(&layer) = self.layers.get(texture) {
            return layer;
        }
        let layer = self
            .assets
            .texture(texture)
            .and_then(|pixels| self.atlas.push(pixels));
        self.layers.insert(texture.to_owned(), layer);
        layer
    }

    /// The look of a block state, or `None` when the jar does not know it (its colour shows).
    pub fn look(&mut self, state: &str) -> Option<Look> {
        if let Some(&look) = self.looks.get(state) {
            return look;
        }
        let look = self.assets.block(state).and_then(|block| {
            let mut skin = Skin::NONE;
            for (i, side) in block.sides.iter().enumerate() {
                let Some(side) = side else { continue };
                let Some(layer) = self.layer(&side.texture) else {
                    continue;
                };
                skin.layers[i] = layer;
                let bits = [
                    (side.swap, Skin::SWAP),
                    (side.flip_u, Skin::FLIP_U),
                    (side.flip_v, Skin::FLIP_V),
                    (side.tint, Skin::TINT),
                ]
                .into_iter()
                .filter(|&(on, _)| on)
                .fold(0, |bits, (_, bit)| bits | bit);
                skin.bits |= bits << (4 * i);
            }
            let plant = block.plant.as_deref().and_then(|t| self.layer(t));
            let textured = skin.layers.iter().any(|&l| l != crate::NO_LAYER);
            textured.then_some(Look { skin, plant })
        });
        self.looks.insert(state.to_owned(), look);
        look
    }
}
