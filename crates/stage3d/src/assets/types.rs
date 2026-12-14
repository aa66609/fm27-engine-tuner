//! Public 3D character, football, and texture DTOs shared across the `assets` pipeline.

/// Logical sub-mesh material slot on an FM27 LOD0 player model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PartKind {
    Shirt,
    Shorts,
    Socks,
    Skin,
    Eyes,
    Boots,
    Hair,
}

/// Decoded 2D RGBA8 sRGB/linear texture ready for `wgpu` upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureRgba8 {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Skinned LOD0 sub-mesh with glTF right-handed vertices and 4-bone skin weights.
#[derive(Debug, Clone, PartialEq)]
pub struct SkinnedSubMesh {
    pub part: PartKind,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

/// Rigid static 3D prop mesh (e.g., official FM27 football normalized to radius `0.1112 m`).
#[derive(Debug, Clone, PartialEq)]
pub struct StaticMesh3d {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

/// Complete 86-bone FM27 LOD0 character rig and PBR textures for one gender.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterModel3d {
    pub bone_names: Vec<String>,
    pub bone_parents: Vec<i32>,
    pub rest_local_pos: Vec<[f32; 3]>,
    pub rest_local_rot: Vec<[f32; 4]>,
    pub rest_local_scale: Vec<[f32; 3]>,
    pub inverse_bind_matrices: Vec<[[f32; 4]; 4]>,
    pub head_bone_index: usize,
    pub parts: Vec<SkinnedSubMesh>,
    pub kit_ao: TextureRgba8,
    pub kit_normal: TextureRgba8,
    pub skins: Vec<TextureRgba8>,
    pub boots_ao: TextureRgba8,
}

/// Full read-only FM27 3D asset pack extracted from the local Unity Addressables folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Fm27Assets3d {
    pub male: CharacterModel3d,
    pub female: CharacterModel3d,
    pub ball_mesh: StaticMesh3d,
    pub ball_texture: TextureRgba8,
    pub pitch_grass: TextureRgba8,
}

/// Unity Addressables directory relative to a Windows installation.
pub const FM27_AA_REL_PATH: &str = "fm_Data/StreamingAssets/aa/StandaloneWindows64";

/// Unity Addressables directory relative to the macOS installation containing `fm.app`.
pub const FM27_AA_REL_PATH_MACOS: &str = "fm.app/Contents/Resources/Data/StreamingAssets/aa/StandaloneOSX";

/// Unity Addressables directory relative to `fm.app` itself.
pub const FM27_AA_BUNDLE_REL_PATH_MACOS: &str = "Contents/Resources/Data/StreamingAssets/aa/StandaloneOSX";
