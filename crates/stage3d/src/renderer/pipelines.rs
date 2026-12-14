//! `wgpu` device initialization, bind group layouts, and 4x MSAA render pipelines.

use super::mesh_gpu::{COLOR_FORMAT, DEPTH_FORMAT, MSAA_SAMPLES, SkinnedVertex, StaticVertex};
use super::overlay_geo::OverlayVertex;
use anyhow::{Result, anyhow};

/// Requests a high-performance device on the platform backend before trying a fallback adapter.
pub async fn init_wgpu_device() -> Result<(wgpu::Device, wgpu::Queue)> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    #[cfg(target_os = "macos")]
    let backend_name = {
        desc.backends = wgpu::Backends::METAL;
        "Metal"
    };
    #[cfg(not(target_os = "macos"))]
    let backend_name = {
        desc.backends = wgpu::Backends::DX12 | wgpu::Backends::VULKAN;
        "DX12/Vulkan"
    };
    let instance = wgpu::Instance::new(desc);

    let adapter = match instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        })
        .await
    {
        Ok(a) => a,
        Err(_) => instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
            })
            .await
            .map_err(|e| anyhow!("no {backend_name} hardware or fallback wgpu adapter found: {e}"))?,
    };

    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("stage3d_device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        })
        .await
        .map_err(|e| anyhow!("wgpu request_device failed: {e}"))?;
    Ok((device, queue))
}

/// All bind group layouts and compiled render pipelines owned by `Stage3dEngine`.
pub struct StagePipelines {
    pub frame_bgl: wgpu::BindGroupLayout,
    pub pitch_bgl: wgpu::BindGroupLayout,
    pub actor_bgl: wgpu::BindGroupLayout,
    pub char_tex_bgl: wgpu::BindGroupLayout,
    pub ball_bgl: wgpu::BindGroupLayout,
    pub shadow_bgl: wgpu::BindGroupLayout,
    pub sky: wgpu::RenderPipeline,
    pub pitch: wgpu::RenderPipeline,
    pub skinned: wgpu::RenderPipeline,
    pub ball_opaque: wgpu::RenderPipeline,
    pub ball_alpha: wgpu::RenderPipeline,
    pub shadow: wgpu::RenderPipeline,
    pub overlay: wgpu::RenderPipeline,
}

struct BindGroupLayouts {
    frame: wgpu::BindGroupLayout,
    pitch: wgpu::BindGroupLayout,
    actor: wgpu::BindGroupLayout,
    char_tex: wgpu::BindGroupLayout,
    ball: wgpu::BindGroupLayout,
    shadow: wgpu::BindGroupLayout,
}

struct WorldPipelines {
    sky: wgpu::RenderPipeline,
    pitch: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    overlay: wgpu::RenderPipeline,
}

struct ActorPipelines {
    skinned: wgpu::RenderPipeline,
    ball_opaque: wgpu::RenderPipeline,
    ball_alpha: wgpu::RenderPipeline,
}

struct PipelineSpec<'a> {
    label: &'a str,
    bgls: &'a [&'a wgpu::BindGroupLayout],
    vs_entry: &'a str,
    fs_entry: &'a str,
    vbufs: &'a [wgpu::VertexBufferLayout<'a>],
    cull_mode: Option<wgpu::Face>,
    blend: Option<wgpu::BlendState>,
    depth: wgpu::DepthStencilState,
}

impl StagePipelines {
    /// Compiles world and actor WGSL shaders and creates all 7 `wgpu 29` 4x MSAA render pipelines.
    pub fn new(device: &wgpu::Device) -> Self {
        let world_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("stage3d_shaders_world"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders_world.wgsl").into()),
        });
        let actors_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("stage3d_shaders_actors"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders_actors.wgsl").into()),
        });
        let bgl = create_bind_group_layouts(device);
        let world = build_world_pipelines(device, &world_shader, &bgl);
        let actors = build_actor_pipelines(device, &actors_shader, &bgl);

        Self {
            frame_bgl: bgl.frame,
            pitch_bgl: bgl.pitch,
            actor_bgl: bgl.actor,
            char_tex_bgl: bgl.char_tex,
            ball_bgl: bgl.ball,
            shadow_bgl: bgl.shadow,
            sky: world.sky,
            pitch: world.pitch,
            skinned: actors.skinned,
            ball_opaque: actors.ball_opaque,
            ball_alpha: actors.ball_alpha,
            shadow: world.shadow,
            overlay: world.overlay,
        }
    }
}

fn create_bind_group_layouts(device: &wgpu::Device) -> BindGroupLayouts {
    let frame = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("stage3d_frame_bgl"),
        entries: &[uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
    });
    let pitch = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("stage3d_pitch_bgl"),
        entries: &[tex_entry(0), sampler_entry(1)],
    });
    let actor = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("stage3d_actor_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            uniform_entry(3, wgpu::ShaderStages::FRAGMENT),
        ],
    });
    let char_tex = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("stage3d_char_tex_bgl"),
        entries: &[tex_entry(0), tex_entry(1), tex_entry(2), tex_entry(3), sampler_entry(4)],
    });
    let ball = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("stage3d_ball_bgl"),
        entries: &[uniform_entry(4, wgpu::ShaderStages::VERTEX_FRAGMENT), tex_entry(5), sampler_entry(6)],
    });
    let shadow = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("stage3d_shadow_bgl"),
        entries: &[uniform_entry(7, wgpu::ShaderStages::FRAGMENT)],
    });
    BindGroupLayouts { frame, pitch, actor, char_tex, ball, shadow }
}

fn build_world_pipelines(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    bgl: &BindGroupLayouts,
) -> WorldPipelines {
    let sky = build_pipeline(device, shader, &PipelineSpec {
        label: "stage3d_sky", bgls: &[&bgl.frame], vs_entry: "vs_sky", fs_entry: "fs_sky",
        vbufs: &[], cull_mode: None, blend: None,
        depth: depth_state(false, wgpu::CompareFunction::Always, 0, 0.0),
    });
    let pitch = build_pipeline(device, shader, &PipelineSpec {
        label: "stage3d_pitch", bgls: &[&bgl.frame, &bgl.pitch], vs_entry: "vs_pitch", fs_entry: "fs_pitch",
        vbufs: &[], cull_mode: None, blend: None,
        depth: depth_state(true, wgpu::CompareFunction::LessEqual, 0, 0.0),
    });
    let shadow = build_pipeline(device, shader, &PipelineSpec {
        label: "stage3d_shadow", bgls: &[&bgl.frame, &bgl.shadow], vs_entry: "vs_shadow", fs_entry: "fs_shadow",
        vbufs: &[], cull_mode: None, blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        depth: depth_state(false, wgpu::CompareFunction::LessEqual, -2, -1.5),
    });
    let overlay_vbuf = [overlay_vertex_layout()];
    let overlay = build_pipeline(device, shader, &PipelineSpec {
        label: "stage3d_overlay", bgls: &[&bgl.frame], vs_entry: "vs_overlay", fs_entry: "fs_overlay",
        vbufs: &overlay_vbuf, cull_mode: None, blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        depth: depth_state(false, wgpu::CompareFunction::LessEqual, -2, -1.5),
    });
    WorldPipelines { sky, pitch, shadow, overlay }
}

fn build_actor_pipelines(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    bgl: &BindGroupLayouts,
) -> ActorPipelines {
    let skinned_vbuf = [skinned_vertex_layout()];
    let skinned = build_pipeline(device, shader, &PipelineSpec {
        label: "stage3d_skinned", bgls: &[&bgl.frame, &bgl.actor, &bgl.char_tex],
        vs_entry: "vs_skinned", fs_entry: "fs_skinned", vbufs: &skinned_vbuf,
        cull_mode: Some(wgpu::Face::Back), blend: None,
        depth: depth_state(true, wgpu::CompareFunction::LessEqual, 0, 0.0),
    });
    let static_vbuf = [static_vertex_layout()];
    let ball_opaque = build_pipeline(device, shader, &PipelineSpec {
        label: "stage3d_ball_opaque", bgls: &[&bgl.frame, &bgl.ball],
        vs_entry: "vs_ball", fs_entry: "fs_ball", vbufs: &static_vbuf,
        cull_mode: Some(wgpu::Face::Back), blend: None,
        depth: depth_state(true, wgpu::CompareFunction::LessEqual, 0, 0.0),
    });
    let ball_alpha = build_pipeline(device, shader, &PipelineSpec {
        label: "stage3d_ball_alpha", bgls: &[&bgl.frame, &bgl.ball],
        vs_entry: "vs_ball", fs_entry: "fs_ball", vbufs: &static_vbuf,
        cull_mode: Some(wgpu::Face::Back), blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        depth: depth_state(false, wgpu::CompareFunction::LessEqual, 0, 0.0),
    });
    ActorPipelines { skinned, ball_opaque, ball_alpha }
}

fn build_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    spec: &PipelineSpec<'_>,
) -> wgpu::RenderPipeline {
    let bgl_opts: Vec<Option<&wgpu::BindGroupLayout>> = spec.bgls.iter().copied().map(Some).collect();
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(spec.label),
        bind_group_layouts: &bgl_opts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(spec.label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(spec.vs_entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: spec.vbufs,
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: spec.cull_mode,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: Some(spec.depth.clone()),
        multisample: wgpu::MultisampleState {
            count: MSAA_SAMPLES,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(spec.fs_entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOR_FORMAT,
                blend: spec.blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn depth_state(
    write: bool,
    compare: wgpu::CompareFunction,
    bias_const: i32,
    bias_slope: f32,
) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: Some(write),
        depth_compare: Some(compare),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState {
            constant: bias_const,
            slope_scale: bias_slope,
            clamp: 0.0,
        },
    }
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn skinned_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
        0 => Float32x3, 1 => Float32x3, 2 => Float32x2,
        3 => Uint32x4, 4 => Float32x4, 5 => Float32x2, 6 => Uint32,
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<SkinnedVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}

fn static_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![
        0 => Float32x3, 1 => Float32x3, 2 => Float32x2,
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<StaticVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}

fn overlay_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
        0 => Float32x3, 1 => Float32, 2 => Float32x3, 3 => Float32,
        4 => Float32x4, 5 => Float32x4, 6 => Float32x4,
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<OverlayVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}
