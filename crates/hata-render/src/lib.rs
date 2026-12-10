//! The 3D view of Hata.
//!
//! GPUI on Linux and Windows gives no way to put a custom wgpu pass into its own frame, so the
//! scene is drawn here, offscreen, into a texture that is read back and shown by the window as
//! an image (`ROADMAP.md`, M1). The same renderer serves the command line, with no window.

mod atlas;
mod blocks;
mod camera;
mod gpu;
mod scene;
mod textures;

pub use atlas::{Atlas, MAX_LAYERS, TEXTURE_SIZE};
pub use blocks::{block_scene, textured_block_scene};
pub use camera::Camera;
pub use gpu::{Image, RenderError, Renderer};
pub use scene::{Ghost, Instance, NO_LAYER, Scene, Skin, block_field, frame_scene};
pub use textures::{Look, Textures};
