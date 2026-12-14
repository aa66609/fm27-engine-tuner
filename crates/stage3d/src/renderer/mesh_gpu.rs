//! GPU vertex/uniform buffers, character/ball uploads, shirt trim-mask baking, and MSAA targets.

use super::math::Mat4;
use super::overlay_geo::{OverlayVertex, ShadowUniforms};
use super::skinning::{MAX_BONES, compute_rest_world_matrices};
use super::textures::{compute_shirt_trim_masks, upload_texture_rgba8};
use crate::assets::{CharacterModel3d, PartKind, StaticMesh3d, TextureRgba8};
use crate::scene::KitStyle3d;
use bytemuck::{Pod, Zeroable, cast_slice};
use wgpu::util::DeviceExt;

/// MSAA sample count used across all 3D stage render pipelines.
pub const MSAA_SAMPLES: u32 = 4;

/// Offscreen color output format matching zero-swizzle `gpui::RenderImage` BGRA8 sRGB.
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;

/// Offscreen depth buffer format shared by opaque geometry, shadows, and 3D overlays.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// GPU vertex format for 86-bone skinned FM27 player sub-meshes.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SkinnedVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
    pub trim_mask: [f32; 2],
    pub part_kind: u32,
    pub _pad: u32,
}

/// GPU vertex format for rigid props such as the official FM27 football.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct StaticVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

/// Per-frame shared camera, viewport, turf luminance, and danger-zone uniform block.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct FrameUniform {
    pub view_proj: Mat4,
    pub inv_view_proj: Mat4,
    pub cam_pos_half_tan: [f32; 4],
    pub viewport_grass_zone: [f32; 4],
    pub target_xz_time: [f32; 4],
}

/// Per-actor kit appearance uniform block in linear RGB.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct ActorUniform {
    pub jersey_cuff: [f32; 4],
    pub shorts_pad: [f32; 4],
    pub socks_pad: [f32; 4],
    pub trim_pad: [f32; 4],
    pub hair_pad: [f32; 4],
    pub boot_pad: [f32; 4],
}

/// Per-frame football model transform, rotation matrix, opacity, and contact flash uniform block.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct BallUniform {
    pub model: Mat4,
    pub rot_only: Mat4,
    pub params: [f32; 4],
}

/// Uploaded GPU buffers for one skinned character sub-mesh.
pub struct GpuSubMesh {
    pub vertex_buf: wgpu::Buffer,
    pub index_buf: wgpu::Buffer,
    pub index_count: u32,
}

/// Uploaded 86-bone FM27 character sub-meshes and per-skin-tone texture bind groups.
pub struct GpuCharacterModel {
    pub parts: Vec<GpuSubMesh>,
    pub material_bind_groups: Vec<wgpu::BindGroup>,
}

/// Uploaded rigid prop mesh buffers (official FM27 football).
pub struct GpuStaticMesh {
    pub vertex_buf: wgpu::Buffer,
    pub index_buf: wgpu::Buffer,
    pub index_count: u32,
}

/// Reusable per-actor GPU storage/uniform buffers so multiple players render in one pass.
pub struct ActorGpuSlot {
    pub bones_buf: wgpu::Buffer,
    pub uniform_buf: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
}

/// Reusable offscreen 4x MSAA color, depth, resolve texture, and aligned readback staging buffer.
pub struct RenderTargets {
    pub width: u32,
    pub height: u32,
    pub padded_bytes_per_row: u32,
    pub msaa_view: wgpu::TextureView,
    pub resolve_tex: wgpu::Texture,
    pub resolve_view: wgpu::TextureView,
    pub depth_view: wgpu::TextureView,
    pub readback_buf: wgpu::Buffer,
}

impl RenderTargets {
    /// Creates offscreen 4x MSAA targets and readback buffer sized to `width x height`.
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let tex_desc = |label, sample_count, format, usage| wgpu::TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: 1,
            sample_count,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        };
        let msaa_tex = device.create_texture(&tex_desc(
            "stage3d_msaa_color",
            MSAA_SAMPLES,
            COLOR_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        ));
        let resolve_tex = device.create_texture(&tex_desc(
            "stage3d_resolve_color",
            1,
            COLOR_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        ));
        let depth_tex = device.create_texture(&tex_desc(
            "stage3d_msaa_depth",
            MSAA_SAMPLES,
            DEPTH_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        ));
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = (width * 4).div_ceil(align) * align;
        let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stage3d_readback"),
            size: u64::from(padded_bytes_per_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self {
            width,
            height,
            padded_bytes_per_row,
            msaa_view: msaa_tex.create_view(&wgpu::TextureViewDescriptor::default()),
            resolve_view: resolve_tex.create_view(&wgpu::TextureViewDescriptor::default()),
            resolve_tex,
            depth_view: depth_tex.create_view(&wgpu::TextureViewDescriptor::default()),
            readback_buf,
        }
    }
}

/// Allocates one reusable per-actor GPU slot (`bone_mats` storage + `ActorUniform`).
pub fn create_actor_slot(device: &wgpu::Device, actor_bgl: &wgpu::BindGroupLayout) -> ActorGpuSlot {
    let bones_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("stage3d_actor_bones"),
        size: (MAX_BONES * std::mem::size_of::<Mat4>()) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("stage3d_actor_uniform"),
        size: std::mem::size_of::<ActorUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("stage3d_actor_bg"),
        layout: actor_bgl,
        entries: &[
            wgpu::BindGroupEntry { binding: 2, resource: bones_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: uniform_buf.as_entire_binding() },
        ],
    });
    ActorGpuSlot { bones_buf, uniform_buf, bind_group }
}

/// Packs linear `KitStyle3d` parameters and cuff enablement into an `ActorUniform`.
pub fn actor_uniform_from_kit(kit: &KitStyle3d) -> ActorUniform {
    let diff = (kit.trim_rgb[0] - kit.shorts_rgb[0])
        .abs()
        .max((kit.trim_rgb[1] - kit.shorts_rgb[1]).abs())
        .max((kit.trim_rgb[2] - kit.shorts_rgb[2]).abs());
    let trim_luma = 0.2126 * kit.trim_rgb[0] + 0.7152 * kit.trim_rgb[1] + 0.0722 * kit.trim_rgb[2];
    let cuff_enabled = if diff > 0.02 || trim_luma > 0.35 { 1.0 } else { 0.0 };
    ActorUniform {
        jersey_cuff: [kit.jersey_rgb[0], kit.jersey_rgb[1], kit.jersey_rgb[2], cuff_enabled],
        shorts_pad: [kit.shorts_rgb[0], kit.shorts_rgb[1], kit.shorts_rgb[2], 0.0],
        socks_pad: [kit.socks_rgb[0], kit.socks_rgb[1], kit.socks_rgb[2], 0.0],
        trim_pad: [kit.trim_rgb[0], kit.trim_rgb[1], kit.trim_rgb[2], 0.0],
        hair_pad: [kit.hair_rgb[0], kit.hair_rgb[1], kit.hair_rgb[2], 0.0],
        boot_pad: [kit.boot_rgb[0], kit.boot_rgb[1], kit.boot_rgb[2], 0.0],
    }
}

/// Uploads an entire 86-bone FM27 character model with baked collar/cuff trim masks and mipmapped textures.
pub fn upload_character_model(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    model: &CharacterModel3d,
    char_tex_bgl: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
) -> GpuCharacterModel {
    let rest_worlds = compute_rest_world_matrices(model);
    let mut parts = Vec::with_capacity(model.parts.len());
    for sub in &model.parts {
        if sub.positions.is_empty() || sub.indices.is_empty() {
            continue;
        }
        let masks = if sub.part == PartKind::Shirt {
            compute_shirt_trim_masks(model, &rest_worlds, sub)
        } else {
            vec![[0.0, 0.0]; sub.positions.len()]
        };
        let part_id = part_kind_id(sub.part);
        let verts: Vec<SkinnedVertex> = (0..sub.positions.len())
            .map(|i| {
                let j = sub.joints.get(i).copied().unwrap_or([0; 4]);
                SkinnedVertex {
                    pos: sub.positions[i],
                    normal: sub.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
                    uv: sub.uvs.get(i).copied().unwrap_or([0.0, 0.0]),
                    joints: [u32::from(j[0]), u32::from(j[1]), u32::from(j[2]), u32::from(j[3])],
                    weights: sub.weights.get(i).copied().unwrap_or([1.0, 0.0, 0.0, 0.0]),
                    trim_mask: masks[i],
                    part_kind: part_id,
                    _pad: 0,
                }
            })
            .collect();
        let vertex_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("stage3d_char_vb"),
            contents: cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("stage3d_char_ib"),
            contents: cast_slice(&sub.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        parts.push(GpuSubMesh { vertex_buf, index_buf, index_count: sub.indices.len() as u32 });
    }

    let kit_ao_view = upload_texture_rgba8(device, queue, &model.kit_ao, false, "kit_ao");
    let kit_nrm_view = upload_texture_rgba8(device, queue, &model.kit_normal, false, "kit_normal");
    let boots_ao_view = upload_texture_rgba8(device, queue, &model.boots_ao, false, "boots_ao");
    let fallback = TextureRgba8 { width: 1, height: 1, rgba: vec![0xC9, 0x9A, 0x74, 0xFF] };
    let skins: &[TextureRgba8] = if model.skins.is_empty() { std::slice::from_ref(&fallback) } else { &model.skins };
    let mut material_bind_groups = Vec::with_capacity(skins.len());
    for skin in skins {
        let skin_view = upload_texture_rgba8(device, queue, skin, true, "skin");
        material_bind_groups.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stage3d_char_mat_bg"),
            layout: char_tex_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&kit_ao_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&kit_nrm_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&skin_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&boots_ao_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        }));
    }
    GpuCharacterModel { parts, material_bind_groups }
}

/// Uploads a static rigid prop mesh (official FM27 football) to GPU buffers.
pub fn upload_static_mesh(device: &wgpu::Device, mesh: &StaticMesh3d) -> GpuStaticMesh {
    let verts: Vec<StaticVertex> = (0..mesh.positions.len())
        .map(|i| StaticVertex {
            pos: mesh.positions[i],
            normal: mesh.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
            uv: mesh.uvs.get(i).copied().unwrap_or([0.0, 0.0]),
        })
        .collect();
    let vertex_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("stage3d_ball_vb"),
        contents: cast_slice(&verts),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let index_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("stage3d_ball_ib"),
        contents: cast_slice(&mesh.indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    GpuStaticMesh { vertex_buf, index_buf, index_count: mesh.indices.len() as u32 }
}

/// Ensures the dynamic overlay vertex buffer can hold `verts`, reallocating if capacity grew.
pub fn ensure_overlay_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buf: &mut wgpu::Buffer,
    cap: &mut usize,
    verts: &[OverlayVertex],
) {
    if verts.is_empty() {
        return;
    }
    if verts.len() > *cap {
        let new_cap = verts.len().next_power_of_two().max(256);
        *buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stage3d_overlay_vb"),
            size: (new_cap * std::mem::size_of::<OverlayVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        *cap = new_cap;
    }
    queue.write_buffer(buf, 0, cast_slice(verts));
}

/// Creates a zero-initialized GPU uniform buffer sized for `ShadowUniforms`.
pub fn create_shadow_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("stage3d_shadow_uniform"),
        size: std::mem::size_of::<ShadowUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn part_kind_id(part: PartKind) -> u32 {
    match part {
        PartKind::Shirt => 0,
        PartKind::Shorts => 1,
        PartKind::Socks => 2,
        PartKind::Skin => 3,
        PartKind::Eyes => 4,
        PartKind::Boots => 5,
        PartKind::Hair => 6,
    }
}
