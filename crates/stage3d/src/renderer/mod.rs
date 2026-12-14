//! Offscreen `wgpu` 3D match-stage renderer outputting sRGB BGRA8 frames for GPUI.

pub mod math;
pub mod mesh_gpu;
pub mod overlay_geo;
mod pipelines;
pub mod skinning;
mod textures;

#[cfg(test)]
mod tests_gpu;
#[cfg(test)]
mod tests_unit;

use self::math::{camera_frame, mul_mat4, quat_to_mat4, translate};
use self::mesh_gpu::{
    ActorGpuSlot, BallUniform, FrameUniform, GpuCharacterModel, GpuStaticMesh, RenderTargets,
    actor_uniform_from_kit, create_actor_slot, create_shadow_buffer, ensure_overlay_buffer,
    upload_character_model, upload_static_mesh,
};
use self::overlay_geo::{OverlayVertex, build_overlay_vertices, build_shadow_uniforms};
use self::pipelines::{StagePipelines, init_wgpu_device};
use self::skinning::build_skin_matrices;
use self::textures::{compute_grass_mean_linear_luma, create_repeat_sampler, upload_texture_rgba8};
use crate::assets::{CharacterModel3d, Fm27Assets3d};
use crate::scene::{RenderedFrameBgra, StageRenderRequest};
use anyhow::{Context, Result};
use bytemuck::{bytes_of, cast_slice};
use fm27_sandbox::sianim::AnimGender;
use fm27_sandbox::sim::DangerZone;

const MIN_FRAME_DIM: u32 = 64;
const MAX_FRAME_DIM: u32 = 2048;
const INITIAL_ACTOR_SLOTS: usize = 8;

/// Persistent `wgpu` GPU device, pipelines, and uploaded FM27 character/ball/turf meshes.
pub struct Stage3dEngine {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipelines: StagePipelines,
    male_cpu: CharacterModel3d,
    female_cpu: CharacterModel3d,
    male_gpu: GpuCharacterModel,
    female_gpu: GpuCharacterModel,
    ball_gpu: GpuStaticMesh,
    grass_mean_luma: f32,
    frame_buf: wgpu::Buffer,
    frame_bg: wgpu::BindGroup,
    pitch_bg: wgpu::BindGroup,
    ball_buf: wgpu::Buffer,
    ball_bg: wgpu::BindGroup,
    shadow_buf: wgpu::Buffer,
    shadow_bg: wgpu::BindGroup,
    actor_slots: Vec<ActorGpuSlot>,
    overlay_vb: wgpu::Buffer,
    overlay_cap: usize,
    targets: Vec<RenderTargets>,
}

impl Stage3dEngine {
    /// Initializes `wgpu` hardware/software device and uploads extracted FM27 3D models.
    pub fn try_new(assets: &Fm27Assets3d) -> Result<Self> {
        let (device, queue) = pollster::block_on(init_wgpu_device())?;
        let pipelines = StagePipelines::new(&device);
        let grass_sampler = create_repeat_sampler(&device, "stage3d_grass_sampler", 16);
        let char_sampler = create_repeat_sampler(&device, "stage3d_char_sampler", 8);

        let male_gpu = upload_character_model(&device, &queue, &assets.male, &pipelines.char_tex_bgl, &char_sampler);
        let female_gpu = upload_character_model(&device, &queue, &assets.female, &pipelines.char_tex_bgl, &char_sampler);
        let ball_gpu = upload_static_mesh(&device, &assets.ball_mesh);

        let grass_view = upload_texture_rgba8(&device, &queue, &assets.pitch_grass, true, "pitch_grass");
        let ball_tex_view = upload_texture_rgba8(&device, &queue, &assets.ball_texture, true, "ball_texture");
        let grass_mean_luma = compute_grass_mean_linear_luma(&assets.pitch_grass);

        let frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stage3d_frame_uniform"),
            size: std::mem::size_of::<FrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stage3d_frame_bg"),
            layout: &pipelines.frame_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: frame_buf.as_entire_binding() }],
        });
        let pitch_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stage3d_pitch_bg"),
            layout: &pipelines.pitch_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&grass_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&grass_sampler) },
            ],
        });
        let ball_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stage3d_ball_uniform"),
            size: std::mem::size_of::<BallUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ball_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stage3d_ball_bg"),
            layout: &pipelines.ball_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 4, resource: ball_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&ball_tex_view) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&char_sampler) },
            ],
        });
        let shadow_buf = create_shadow_buffer(&device);
        let shadow_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stage3d_shadow_bg"),
            layout: &pipelines.shadow_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 7, resource: shadow_buf.as_entire_binding() }],
        });
        let actor_slots = (0..INITIAL_ACTOR_SLOTS)
            .map(|_| create_actor_slot(&device, &pipelines.actor_bgl))
            .collect();
        let overlay_cap = 2048usize;
        let overlay_vb = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stage3d_overlay_vb"),
            size: (overlay_cap * std::mem::size_of::<OverlayVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Ok(Self {
            device,
            queue,
            pipelines,
            male_cpu: assets.male.clone(),
            female_cpu: assets.female.clone(),
            male_gpu,
            female_gpu,
            ball_gpu,
            grass_mean_luma,
            frame_buf,
            frame_bg,
            pitch_bg,
            ball_buf,
            ball_bg,
            shadow_buf,
            shadow_bg,
            actor_slots,
            overlay_vb,
            overlay_cap,
            targets: Vec::with_capacity(2),
        })
    }

    /// Renders one 3D frame into sRGB BGRA8 bytes matching `req.width x req.height` (clamped `64..=2048`).
    pub fn render_frame(&mut self, req: &StageRenderRequest) -> Result<RenderedFrameBgra> {
        let width = req.width.clamp(MIN_FRAME_DIM, MAX_FRAME_DIM);
        let height = req.height.clamp(MIN_FRAME_DIM, MAX_FRAME_DIM);
        self.ensure_render_target(width, height);
        let prepared = self.prepare_frame_uniforms(req, width, height);
        self.encode_render_passes(req, &prepared);
        self.readback_bgra_frame(width, height)
    }

    fn ensure_render_target(&mut self, width: u32, height: u32) {
        if let Some(pos) = self.targets.iter().position(|t| t.width == width && t.height == height) {
            if pos != 0 {
                self.targets.swap(0, pos);
            }
            return;
        }
        if self.targets.len() >= 2 {
            self.targets.pop();
        }
        self.targets.insert(0, RenderTargets::new(&self.device, width, height));
    }

    fn prepare_frame_uniforms(
        &mut self,
        req: &StageRenderRequest,
        width: u32,
        height: u32,
    ) -> PreparedFrame {
        let cam = camera_frame(&req.camera, width as f32 / height as f32);
        let frame_u = FrameUniform {
            view_proj: cam.view_proj,
            inv_view_proj: cam.inv_view_proj,
            cam_pos_half_tan: [cam.eye[0], cam.eye[1], cam.eye[2], cam.half_tan],
            viewport_grass_zone: [
                width as f32,
                height as f32,
                self.grass_mean_luma,
                danger_zone_id(req.overlay.danger_zone) as f32,
            ],
            target_xz_time: [req.camera.target[0], req.camera.target[2], req.anim_time_sec, 0.0],
        };
        self.queue.write_buffer(&self.frame_buf, 0, bytes_of(&frame_u));

        while self.actor_slots.len() < req.actors.len() {
            self.actor_slots.push(create_actor_slot(&self.device, &self.pipelines.actor_bgl));
        }
        for (i, actor) in req.actors.iter().enumerate() {
            let cpu = match actor.gender {
                AnimGender::Female => &self.female_cpu,
                AnimGender::Male | AnimGender::Official => &self.male_cpu,
            };
            let skin_mats = build_skin_matrices(cpu, actor.bone_world_local.as_ref(), actor.world_anchor_xz, actor.yaw_rad);
            let au = actor_uniform_from_kit(&actor.kit);
            self.queue.write_buffer(&self.actor_slots[i].bones_buf, 0, cast_slice(&skin_mats));
            self.queue.write_buffer(&self.actor_slots[i].uniform_buf, 0, bytes_of(&au));
        }

        let ball_opacity = req.ball.as_ref().map_or(0.0, |b| b.opacity.clamp(0.0, 1.0));
        if let Some(ball) = &req.ball
            && ball_opacity > 0.01
        {
            let rot = quat_to_mat4(ball.spin_quat);
            let bu = BallUniform {
                model: mul_mat4(&translate(ball.pos), &rot),
                rot_only: rot,
                params: [ball_opacity, ball.contact_flash.clamp(0.0, 1.0), 0.0, 0.0],
            };
            self.queue.write_buffer(&self.ball_buf, 0, bytes_of(&bu));
        }

        let shadow_u = build_shadow_uniforms(req);
        self.queue.write_buffer(&self.shadow_buf, 0, bytes_of(&shadow_u));

        let overlay_verts = build_overlay_vertices(req, &cam, width, height);
        ensure_overlay_buffer(&self.device, &self.queue, &mut self.overlay_vb, &mut self.overlay_cap, &overlay_verts);

        PreparedFrame {
            width,
            height,
            ball_opacity,
            has_shadows: shadow_u.counts[0] > 0 || shadow_u.counts[1] > 0,
            overlay_vert_count: overlay_verts.len() as u32,
        }
    }

    fn encode_render_passes(&self, req: &StageRenderRequest, frame: &PreparedFrame) {
        let rt = &self.targets[0];
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("stage3d_frame_enc"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("stage3d_main_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &rt.msaa_view,
                    depth_slice: None,
                    resolve_target: Some(&rt.resolve_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.8550, g: 0.8879, b: 0.8550, a: 1.0 }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &rt.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            pass.set_bind_group(0, &self.frame_bg, &[]);
            pass.set_pipeline(&self.pipelines.sky);
            pass.draw(0..3, 0..1);

            pass.set_pipeline(&self.pipelines.pitch);
            pass.set_bind_group(1, &self.pitch_bg, &[]);
            pass.draw(0..6, 0..1);

            if !req.actors.is_empty() {
                pass.set_pipeline(&self.pipelines.skinned);
                for (i, actor) in req.actors.iter().enumerate() {
                    let gpu = match actor.gender {
                        AnimGender::Female => &self.female_gpu,
                        AnimGender::Male | AnimGender::Official => &self.male_gpu,
                    };
                    let mat_bg = &gpu.material_bind_groups[actor.kit.skin_idx % gpu.material_bind_groups.len()];
                    pass.set_bind_group(1, &self.actor_slots[i].bind_group, &[]);
                    pass.set_bind_group(2, mat_bg, &[]);
                    for part in &gpu.parts {
                        pass.set_vertex_buffer(0, part.vertex_buf.slice(..));
                        pass.set_index_buffer(part.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..part.index_count, 0, 0..1);
                    }
                }
            }

            if frame.ball_opacity >= 0.999 && self.ball_gpu.index_count > 0 {
                self.draw_ball_pass(&mut pass, &self.pipelines.ball_opaque);
            }
            if frame.has_shadows {
                pass.set_pipeline(&self.pipelines.shadow);
                pass.set_bind_group(1, &self.shadow_bg, &[]);
                pass.draw(0..6, 0..1);
            }
            if frame.overlay_vert_count > 0 {
                pass.set_pipeline(&self.pipelines.overlay);
                pass.set_vertex_buffer(0, self.overlay_vb.slice(..));
                pass.draw(0..frame.overlay_vert_count, 0..1);
            }
            if frame.ball_opacity > 0.01 && frame.ball_opacity < 0.999 && self.ball_gpu.index_count > 0 {
                self.draw_ball_pass(&mut pass, &self.pipelines.ball_alpha);
            }
        }

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &rt.resolve_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &rt.readback_buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(rt.padded_bytes_per_row),
                    rows_per_image: Some(frame.height),
                },
            },
            wgpu::Extent3d { width: frame.width, height: frame.height, depth_or_array_layers: 1 },
        );
        self.queue.submit(Some(encoder.finish()));
    }

    fn draw_ball_pass<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, pipeline: &'a wgpu::RenderPipeline) {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(1, &self.ball_bg, &[]);
        pass.set_vertex_buffer(0, self.ball_gpu.vertex_buf.slice(..));
        pass.set_index_buffer(self.ball_gpu.index_buf.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.ball_gpu.index_count, 0, 0..1);
    }

    fn readback_bgra_frame(&self, width: u32, height: u32) -> Result<RenderedFrameBgra> {
        let rt = &self.targets[0];
        let slice = rt.readback_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().context("GPU readback channel closed")?.context("GPU readback buffer map failed")?;

        let mapped = slice.get_mapped_range();
        let unpadded = (width as usize) * 4;
        let padded = rt.padded_bytes_per_row as usize;
        let mut bgra = Vec::with_capacity(unpadded * (height as usize));
        for row in 0..(height as usize) {
            let off = row * padded;
            bgra.extend_from_slice(&mapped[off..off + unpadded]);
        }
        drop(mapped);
        rt.readback_buf.unmap();
        Ok(RenderedFrameBgra { width, height, bgra })
    }
}

struct PreparedFrame {
    width: u32,
    height: u32,
    ball_opacity: f32,
    has_shadows: bool,
    overlay_vert_count: u32,
}

fn danger_zone_id(zone: DangerZone) -> u32 {
    match zone {
        DangerZone::Open => 0,
        DangerZone::TouchlineTrap => 1,
        DangerZone::BoxEdgePocket => 2,
        DangerZone::CounterBreak => 3,
    }
}
