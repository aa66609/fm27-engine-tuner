struct FrameUniform {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    cam_pos_half_tan: vec4<f32>,
    viewport_grass_zone: vec4<f32>,
    target_xz_time: vec4<f32>,
};

struct ActorUniform {
    jersey_cuff: vec4<f32>,
    shorts_pad: vec4<f32>,
    socks_pad: vec4<f32>,
    trim_pad: vec4<f32>,
    hair_pad: vec4<f32>,
    boot_pad: vec4<f32>,
};

struct BallUniform {
    model: mat4x4<f32>,
    rot_only: mat4x4<f32>,
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: FrameUniform;
@group(1) @binding(2) var<storage, read> bone_mats: array<mat4x4<f32>, 86>;
@group(1) @binding(3) var<uniform> actor: ActorUniform;
@group(1) @binding(4) var<uniform> ball_u: BallUniform;
@group(1) @binding(5) var t_ball: texture_2d<f32>;
@group(1) @binding(6) var s_ball: sampler;
@group(2) @binding(0) var t_kit_ao: texture_2d<f32>;
@group(2) @binding(1) var t_kit_normal: texture_2d<f32>;
@group(2) @binding(2) var t_skin: texture_2d<f32>;
@group(2) @binding(3) var t_boots_ao: texture_2d<f32>;
@group(2) @binding(4) var s_char: sampler;

const EXPOSURE: f32 = 2.0;
const SUN_DIR: vec3<f32> = vec3<f32>(-0.4964, 0.7672, -0.4062);
const SUN_COLOR: vec3<f32> = vec3<f32>(1.0000, 0.9047, 0.7231);
const SUN_E: f32 = 0.7799;
const HEMI_SKY: vec3<f32> = vec3<f32>(0.7379, 0.8714, 1.0000);
const HEMI_GROUND: vec3<f32> = vec3<f32>(0.0844, 0.1470, 0.0382);
const HEMI_E: f32 = 0.3661;
const FILL_DIR: vec3<f32> = vec3<f32>(0.6594, 0.4616, 0.5934);
const FILL_COLOR: vec3<f32> = vec3<f32>(0.5776, 0.7305, 0.9301);
const FILL_E: f32 = 0.2069;
const RIM_DIR: vec3<f32> = vec3<f32>(0.0000, 0.3363, 0.9417);
const RIM_COLOR: vec3<f32> = vec3<f32>(1.0000, 0.9387, 0.8228);
const RIM_E: f32 = 0.1592;
const RIM_FRESNEL_POWER: f32 = 3.0;
const RIM_FRESNEL_STRENGTH: f32 = 0.28;
const SKY_HORIZON: vec3<f32> = vec3<f32>(0.8550, 0.8879, 0.8550);
const FOG_COLOR: vec3<f32> = vec3<f32>(0.8070, 0.8632, 0.8228);
const FOG_NEAR_M: f32 = 34.0;
const FOG_FAR_M: f32 = 120.0;
const FOG_MAX: f32 = 0.94;
const BALL_ALBEDO_SCALE: f32 = 0.96;
const BALL_SPEC_EXP: f32 = 48.0;
const BALL_SPEC_STRENGTH: f32 = 0.22;
const BALL_F0: f32 = 0.04;
const BALL_FLASH_GOLD: vec3<f32> = vec3<f32>(0.7682, 0.3916, 0.0242);
const BALL_FLASH_GAIN: f32 = 1.6;

fn irradiance(n: vec3<f32>) -> vec3<f32> {
    let hemi = mix(HEMI_GROUND, HEMI_SKY, 0.5 * n.y + 0.5) * HEMI_E;
    return SUN_COLOR * SUN_E * max(dot(n, SUN_DIR), 0.0)
        + hemi
        + FILL_COLOR * FILL_E * max(dot(n, FILL_DIR), 0.0)
        + RIM_COLOR * RIM_E * max(dot(n, RIM_DIR), 0.0);
}

fn irradiance_wrap(n: vec3<f32>, wrap: f32) -> vec3<f32> {
    let inv = 1.0 / (1.0 + wrap);
    let hemi = mix(HEMI_GROUND, HEMI_SKY, 0.5 * n.y + 0.5) * HEMI_E;
    return SUN_COLOR * SUN_E * saturate((dot(n, SUN_DIR) + wrap) * inv)
        + hemi
        + FILL_COLOR * FILL_E * saturate((dot(n, FILL_DIR) + wrap) * inv)
        + RIM_COLOR * RIM_E * saturate((dot(n, RIM_DIR) + wrap) * inv);
}

fn actor_rim(n: vec3<f32>, v: vec3<f32>) -> vec3<f32> {
    let f = pow(1.0 - saturate(dot(n, v)), RIM_FRESNEL_POWER);
    return RIM_COLOR * (RIM_FRESNEL_STRENGTH * f * saturate(dot(n, RIM_DIR) + 0.35));
}

fn tonemap_pbr_neutral(c_in: vec3<f32>) -> vec3<f32> {
    let c = max(c_in * EXPOSURE, vec3<f32>(0.0));
    let start = 0.76;
    let desat = 0.15;
    let x = min(c.r, min(c.g, c.b));
    let off = select(0.04, x - 6.25 * x * x, x < 0.08);
    var col = c - vec3<f32>(off);
    let peak = max(col.r, max(col.g, col.b));
    if (peak < start) {
        return max(col, vec3<f32>(0.0));
    }
    let d = 1.0 - start;
    let new_peak = 1.0 - d * d / (peak + d - start);
    col *= new_peak / peak;
    let g = 1.0 - 1.0 / (desat * (peak - new_peak) + 1.0);
    return mix(col, vec3<f32>(new_peak), g);
}

fn apply_fog(display_rgb: vec3<f32>, dist_xz_m: f32) -> vec3<f32> {
    let f = FOG_MAX * smoothstep(FOG_NEAR_M, FOG_FAR_M, dist_xz_m);
    let fogged = mix(display_rgb, FOG_COLOR, f);
    let horizon_blend = smoothstep(122.0, 138.0, dist_xz_m);
    return mix(fogged, SKY_HORIZON, horizon_blend);
}

fn perturb_normal(
    n: vec3<f32>,
    world_pos: vec3<f32>,
    uv: vec2<f32>,
    map_sample: vec3<f32>,
    strength: f32,
) -> vec3<f32> {
    let dp1 = dpdx(world_pos);
    let dp2 = dpdy(world_pos);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);
    let det = duv1.x * duv2.y - duv1.y * duv2.x;
    let det_sign = select(-1.0, 1.0, det >= 0.0);
    let t_raw = (dp1 * duv2.y - dp2 * duv1.y) * det_sign;
    let b_raw = (dp2 * duv1.x - dp1 * duv2.x) * det_sign;
    let t_proj = t_raw - n * dot(t_raw, n);
    let b_proj = b_raw - n * dot(b_raw, n);
    let tl2 = dot(t_proj, t_proj);
    let bl2 = dot(b_proj, b_proj);
    if (abs(det) < 1e-14 || tl2 < 1e-18 || bl2 < 1e-18) {
        return n;
    }
    let t = t_proj * inverseSqrt(tl2);
    let b = b_proj * inverseSqrt(bl2);
    var map_n = map_sample * 2.0 - vec3<f32>(1.0);
    map_n.x *= strength;
    map_n.y *= -strength;
    return normalize(t * map_n.x + b * map_n.y + n * map_n.z);
}

struct SkinnedIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) joints: vec4<u32>,
    @location(4) weights: vec4<f32>,
    @location(5) trim_mask: vec2<f32>,
    @location(6) part_kind: u32,
};

struct SkinnedOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_n: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) trim_mask: vec2<f32>,
    @location(4) @interpolate(flat) part_kind: u32,
};

@vertex
fn vs_skinned(in: SkinnedIn) -> SkinnedOut {
    let j0 = min(in.joints.x, 85u);
    let j1 = min(in.joints.y, 85u);
    let j2 = min(in.joints.z, 85u);
    let j3 = min(in.joints.w, 85u);
    let skin_m = bone_mats[j0] * in.weights.x
        + bone_mats[j1] * in.weights.y
        + bone_mats[j2] * in.weights.z
        + bone_mats[j3] * in.weights.w;
    let wp = (skin_m * vec4<f32>(in.pos, 1.0)).xyz;
    let raw_n = (skin_m * vec4<f32>(in.normal, 0.0)).xyz;
    let wn = select(vec3<f32>(0.0, 1.0, 0.0), normalize(raw_n), dot(raw_n, raw_n) > 1e-10);
    return SkinnedOut(
        frame.view_proj * vec4<f32>(wp, 1.0),
        wp,
        wn,
        in.uv,
        in.trim_mask,
        in.part_kind,
    );
}

@fragment
fn fs_skinned(in: SkinnedOut) -> @location(0) vec4<f32> {
    let kit_ao = textureSample(t_kit_ao, s_char, in.uv).r;
    let kit_n_tex = textureSample(t_kit_normal, s_char, in.uv).rgb;
    let skin_tex = textureSample(t_skin, s_char, in.uv).rgb;
    let boots_ao = textureSample(t_boots_ao, s_char, in.uv).r;
    let base_n = normalize(in.world_n);
    let kit_n = perturb_normal(base_n, in.world_pos, in.uv, kit_n_tex, 0.55);
    let cam_pos = frame.cam_pos_half_tan.xyz;
    let v = normalize(cam_pos - in.world_pos);
    let h_sun = normalize(SUN_DIR + v);

    var hdr = vec3<f32>(0.0);
    if (in.part_kind == 0u) {
        let is_trim = max(step(0.5, in.trim_mask.x), step(0.5, in.trim_mask.y) * actor.jersey_cuff.w);
        let col = mix(actor.jersey_cuff.rgb, actor.trim_pad.rgb, is_trim);
        let ao = mix(1.0, kit_ao, 0.30);
        let ndv = saturate(dot(kit_n, v));
        let sheen = 0.08 * pow(1.0 - ndv, 5.0) * (SUN_COLOR * SUN_E + HEMI_SKY * HEMI_E);
        let spec = SUN_COLOR * SUN_E * 0.05 * pow(saturate(dot(kit_n, h_sun)), 14.0);
        hdr = col * ao * irradiance(kit_n) + sheen + spec + actor_rim(kit_n, v);
    } else if (in.part_kind == 1u) {
        let ao = mix(1.0, kit_ao, 0.30);
        let spec = SUN_COLOR * SUN_E * 0.07 * pow(saturate(dot(kit_n, h_sun)), 20.0);
        hdr = actor.shorts_pad.rgb * ao * irradiance(kit_n) + spec + actor_rim(kit_n, v);
    } else if (in.part_kind == 2u) {
        let ao = mix(1.0, kit_ao, 0.30);
        hdr = actor.socks_pad.rgb * ao * irradiance(kit_n) + actor_rim(kit_n, v);
    } else if (in.part_kind == 3u) {
        let spec = SUN_COLOR * SUN_E * 0.05 * pow(saturate(dot(base_n, h_sun)), 24.0);
        hdr = skin_tex * irradiance_wrap(base_n, 0.25) + spec + actor_rim(base_n, v) * 0.75;
    } else if (in.part_kind == 4u) {
        let sclera = vec3<f32>(0.88, 0.89, 0.91);
        let spec = SUN_COLOR * SUN_E * 0.45 * pow(saturate(dot(base_n, h_sun)), 96.0);
        hdr = sclera * irradiance(base_n) + spec;
    } else if (in.part_kind == 5u) {
        let ao = mix(1.0, boots_ao, 0.50);
        let spec = SUN_COLOR * SUN_E * 0.26 * pow(saturate(dot(base_n, h_sun)), 64.0);
        hdr = actor.boot_pad.rgb * ao * irradiance(base_n) + spec + actor_rim(base_n, v);
    } else {
        let aniso_n = normalize(base_n + vec3<f32>(0.0, 0.25, 0.0));
        let spec = SUN_COLOR * SUN_E * 0.14 * pow(saturate(dot(aniso_n, h_sun)), 24.0);
        hdr = actor.hair_pad.rgb * irradiance(base_n) + spec + actor_rim(base_n, v);
    }

    let mapped = tonemap_pbr_neutral(hdr);
    let dist_xz = length(in.world_pos.xz - cam_pos.xz);
    return vec4<f32>(apply_fog(mapped, dist_xz), 1.0);
}

struct BallIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct BallOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_n: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

@vertex
fn vs_ball(in: BallIn) -> BallOut {
    let wp = (ball_u.model * vec4<f32>(in.pos, 1.0)).xyz;
    let raw_n = (ball_u.rot_only * vec4<f32>(in.normal, 0.0)).xyz;
    let wn = select(vec3<f32>(0.0, 1.0, 0.0), normalize(raw_n), dot(raw_n, raw_n) > 1e-10);
    return BallOut(frame.view_proj * vec4<f32>(wp, 1.0), wp, wn, in.uv);
}

fn shade_ball(n: vec3<f32>, v: vec3<f32>, bc_tex: vec3<f32>, flash: f32) -> vec3<f32> {
    let albedo = bc_tex * BALL_ALBEDO_SCALE;
    let h = normalize(SUN_DIR + v);
    let fres = BALL_F0 + (1.0 - BALL_F0) * pow(1.0 - saturate(dot(n, v)), 5.0);
    let spec = SUN_COLOR * SUN_E * BALL_SPEC_STRENGTH
        * pow(saturate(dot(n, h)), BALL_SPEC_EXP)
        * (0.6 + 0.4 * fres);
    let warm = BALL_FLASH_GOLD * (BALL_FLASH_GAIN * flash * (0.35 + 0.65 * pow(1.0 - saturate(dot(n, v)), 2.0)));
    return albedo * irradiance(n) + spec + warm;
}

@fragment
fn fs_ball(in: BallOut) -> @location(0) vec4<f32> {
    let bc = textureSample(t_ball, s_ball, in.uv).rgb;
    let n = normalize(in.world_n);
    let cam_pos = frame.cam_pos_half_tan.xyz;
    let v = normalize(cam_pos - in.world_pos);
    let hdr = shade_ball(n, v, bc, ball_u.params.y);
    let mapped = tonemap_pbr_neutral(hdr);
    let dist_xz = length(in.world_pos.xz - cam_pos.xz);
    return vec4<f32>(apply_fog(mapped, dist_xz), ball_u.params.x);
}
