//! Minecraft's look for the block view: each block state's look from the user's client jar
//! (`hata_mc`), its textures gathered into an [`Atlas`], and the [`Skin`] its parts wear. Without
//! a jar the view keeps its colours (`crate::blocks`).

use std::collections::HashMap;
use std::path::PathBuf;

use hata_mc::{AssetError, Assets, ClientJar};

use crate::Skin;
use crate::atlas::Atlas;

/// What one block state wears: a skin for its parts and, for a potted plant, the atlas layer
/// of its plant. A see-through block is drawn blended, after the solid ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub skin: Skin,
    pub plant: Option<u16>,
    pub translucent: bool,
}

/// Block looks read from one jar and the packs over it, and the atlas of the textures they use
/// so far.
pub struct Textures {
    assets: Assets,
    atlas: Atlas,
    layers: HashMap<String, Option<u16>>,
    looks: HashMap<String, Option<Look>>,
}

impl Textures {
    /// The jar, with resource packs laid over it (the first on top).
    pub fn open(jar: &ClientJar, packs: &[PathBuf]) -> Result<Self, AssetError> {
        let mut assets = Assets::open(&jar.path)?;
        for pack in packs.iter().rev() {
            assets = assets.with_pack(pack)?;
        }
        Ok(Self::new(assets))
    }

    pub fn new(assets: Assets) -> Self {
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
            let translucent = block.sides.iter().flatten().any(|side| side.translucent);
            if translucent {
                skin.bits |= Skin::TRANSLUCENT;
            }
            textured.then_some(Look {
                skin,
                plant,
                translucent,
            })
        });
        self.looks.insert(state.to_owned(), look);
        look
    }
}
