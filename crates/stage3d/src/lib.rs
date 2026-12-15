//! Pure-Rust FM27 local UnityFS 3D model extractor and `wgpu` offscreen 86-bone stage renderer.

pub mod assets;
pub mod renderer;
pub mod scene;

pub use assets::{
    CharacterModel3d, Fm27Assets3d, PartKind, SkinnedSubMesh, StaticMesh3d, TextureRgba8,
    load_or_extract_fm27_assets,
};
pub use renderer::Stage3dEngine;
pub use scene::{
    ActorRender3d, BallRender3d, KitStyle3d, OverlayRender3d, RenderedFrameBgra, StageCamera3d,
    StageRenderRequest,
};
