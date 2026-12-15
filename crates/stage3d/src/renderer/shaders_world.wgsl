struct FrameUniform {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    cam_pos_half_tan: vec4<f32>,
    viewport_grass_zone: vec4<f32>,
    target_xz_time: vec4<f32>,
};

struct ShadowUniform {
    counts: vec4<u32>,
    ball_pos: vec4<f32>,
    actors: array<vec4<f32>, 32>,
};

@group(0) @binding(0) var<uniform> frame: FrameUniform;
@group(1) @binding(0) var t_grass: texture_2d<f32>;
@group(1) @binding(1) var s_grass: sampler;
@group(1) @binding(7) var<uniform> shadows: ShadowUniform;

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
const SKY_ZENITH: vec3<f32> = vec3<f32>(0.6724, 0.7913, 0.8632);
const SKY_HORIZON: vec3<f32> = vec3<f32>(0.8550, 0.8879, 0.8550);
const FOG_COLOR: vec3<f32> = vec3<f32>(0.8070, 0.8632, 0.8228);
const FOG_NEAR_M: f32 = 34.0;
const FOG_FAR_M: f32 = 120.0;
const FOG_MAX: f32 = 0.94;
const STRIPE_W: f32 = 5.8333;
const TURF_ALBEDO_LIGHT: vec3<f32> = vec3<f32>(0.1018, 0.2149, 0.0534);
const TURF_ALBEDO_DARK: vec3<f32> = vec3<f32>(0.0740, 0.1648, 0.0434);
const TURF_ALBEDO_MID: vec3<f32> = vec3<f32>(0.0871, 0.1876, 0.0481);
const GRASS_DETAIL_MIX: f32 = 0.55;
const GRASS_TILE_M: f32 = 4.0;
const GRASS_TILE2_M: f32 = 13.7;
const GRASS_TILE2_MIX: f32 = 0.25;
const LINE_ALBEDO: vec3<f32> = vec3<f32>(0.80, 0.82, 0.78);
const SHADOW_INK: vec3<f32> = vec3<f32>(0.0033, 0.0137, 0.0070);
const SHADOW_OUTER_A: f32 = 0.32;
const SHADOW_CORE_A: f32 = 0.45;
const SHADOW_SUN_SHIFT: f32 = 0.25;
const SHADOW_SUN_STRETCH: f32 = 1.25;

fn irradiance(n: vec3<f32>) -> vec3<f32> {
    let hemi = mix(HEMI_GROUND, HEMI_SKY, 0.5 * n.y + 0.5) * HEMI_E;
    return SUN_COLOR * SUN_E * max(dot(n, SUN_DIR), 0.0)
        + hemi
        + FILL_COLOR * FILL_E * max(dot(n, FILL_DIR), 0.0)
        + RIM_COLOR * RIM_E * max(dot(n, RIM_DIR), 0.0);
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

fn sky(view_dir: vec3<f32>) -> vec3<f32> {
    let t = smoothstep(-0.02, 0.45, view_dir.y);
    return mix(SKY_HORIZON, SKY_ZENITH, t);
}

fn apply_fog(display_rgb: vec3<f32>, dist_xz_m: f32) -> vec3<f32> {
    let f = FOG_MAX * smoothstep(FOG_NEAR_M, FOG_FAR_M, dist_xz_m);
    let fogged = mix(display_rgb, FOG_COLOR, f);
    let horizon_blend = smoothstep(122.0, 138.0, dist_xz_m);
    return mix(fogged, SKY_HORIZON, horizon_blend);
}

fn quad_corner(vid: u32, half_extent: f32) -> vec2<f32> {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(1.0, -1.0),
    );
    return corners[vid] * half_extent;
}

struct SkyOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) ndc_xy: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) vid: u32) -> SkyOut {
    var pts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0),
    );
    let p = pts[vid];
    return SkyOut(vec4<f32>(p, 0.99999, 1.0), p);
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let far_w = frame.inv_view_proj * vec4<f32>(in.ndc_xy, 1.0, 1.0);
    let inv_w = 1.0 / select(far_w.w, 1e-5, abs(far_w.w) < 1e-5);
    let world_far = far_w.xyz * inv_w;
    let view_dir = normalize(world_far - frame.cam_pos_half_tan.xyz);
    return vec4<f32>(sky(view_dir), 1.0);
}

struct PitchOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
};

@vertex
fn vs_pitch(@builtin(vertex_index) vid: u32) -> PitchOut {
    let xz = frame.cam_pos_half_tan.xz + quad_corner(vid, 160.0);
    let wp = vec3<f32>(xz.x, 0.0, xz.y);
    return PitchOut(frame.view_proj * vec4<f32>(wp, 1.0), wp);
}

fn line_cov(d: f32) -> f32 {
    let fw = max(fwidth(d), 0.004);
    let half_w = max(0.06, 0.5 * fw);
    let cov = 1.0 - smoothstep(half_w - 0.5 * fw, half_w + 0.5 * fw, d);
    return cov * min(1.0, 0.06 / half_w);
}

fn seg_dist(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return length(pa - ba * h);
}

fn metric_grid_cov(p_xz: vec2<f32>, origin_xz: vec2<f32>) -> f32 {
    let dx = abs(fract(p_xz.x / 5.0 + 0.5) - 0.5) * 5.0;
    let dz = abs(fract(p_xz.y / 5.0 + 0.5) - 0.5) * 5.0;
    let cov = max(line_cov(dx), line_cov(dz));
    let fade = 1.0 - smoothstep(18.0, 36.0, length(p_xz - origin_xz));
    return cov * 0.18 * fade;
}

fn danger_zone_line_cov(p_xz: vec2<f32>, zone: i32, origin_xz: vec2<f32>) -> f32 {
    if (zone == 1) {
        let d_solid = seg_dist(p_xz, vec2<f32>(-2.55, -3.0), vec2<f32>(-2.55, 3.0));
        let d_inner = seg_dist(p_xz, vec2<f32>(-1.68, -2.9), vec2<f32>(-1.68, 2.9));
        let phase = fract(p_xz.y / 0.8);
        let dash = 1.0 - smoothstep(0.46, 0.54, phase);
        return max(line_cov(d_solid) * 0.85, line_cov(d_inner) * dash * 0.55);
    }
    if (zone == 2) {
        let d_front = seg_dist(p_xz, vec2<f32>(-2.7, 2.05), vec2<f32>(2.7, 2.05));
        let d_left = seg_dist(p_xz, vec2<f32>(-2.7, 2.05), vec2<f32>(-2.7, 2.9));
        let d_right = seg_dist(p_xz, vec2<f32>(2.7, 2.05), vec2<f32>(2.7, 2.9));
        return max(line_cov(d_front), max(line_cov(d_left), line_cov(d_right))) * 0.78;
    }
    if (zone == 3) {
        let d_l = seg_dist(p_xz, vec2<f32>(-1.75, -2.9), vec2<f32>(-1.75, 2.9));
        let d_r = seg_dist(p_xz, vec2<f32>(1.75, -2.9), vec2<f32>(1.75, 2.9));
        let d_cl = seg_dist(p_xz, vec2<f32>(-0.7, 1.15), vec2<f32>(0.0, 1.85));
        let d_cr = seg_dist(p_xz, vec2<f32>(0.0, 1.85), vec2<f32>(0.7, 1.15));
        let lane = max(line_cov(d_l), line_cov(d_r)) * 0.48;
        let chev = max(line_cov(d_cl), line_cov(d_cr)) * 0.62;
        return max(max(lane, chev), metric_grid_cov(p_xz, origin_xz));
    }
    let ch_h = line_cov(seg_dist(p_xz, vec2<f32>(-0.48, 0.0), vec2<f32>(0.48, 0.0))) * 0.28;
    let ch_v = line_cov(seg_dist(p_xz, vec2<f32>(0.0, -0.48), vec2<f32>(0.0, 0.48))) * 0.28;
    return max(metric_grid_cov(p_xz, origin_xz), max(ch_h, ch_v));
}

fn danger_zone_tint(p_xz: vec2<f32>, zone: i32) -> vec4<f32> {
    if (zone == 1 && abs(p_xz.x + 2.1) <= 0.425 && abs(p_xz.y) <= 2.9) {
        return vec4<f32>(0.90, 0.05, 0.11, 0.22);
    }
    if (zone == 2 && abs(p_xz.x) <= 2.65 && abs(p_xz.y - 1.35) <= 0.675) {
        return vec4<f32>(0.05, 0.42, 0.28, 0.14);
    }
    return vec4<f32>(0.0);
}

fn turf_albedo(p: vec3<f32>, v: vec3<f32>, grass_mean_luma: f32) -> vec3<f32> {
    let u = p.z / (2.0 * STRIPE_W);
    let tri = abs(fract(u) - 0.5) * 2.0;
    let aa = fwidth(u) * 1.5;
    let light_w = smoothstep(0.5 - aa, 0.5 + aa, tri);
    let v_xz_len = length(v.xz);
    let align_z = select(0.5, abs(v.z) / v_xz_len, v_xz_len > 1e-4);
    let grain = mix(0.55, 1.0, align_z);
    let band = mix(TURF_ALBEDO_DARK, TURF_ALBEDO_LIGHT, light_w);
    let base = mix(TURF_ALBEDO_MID, band, grain);
    let uv1 = p.xz / GRASS_TILE_M;
    let rot_m = mat2x2<f32>(0.7986, -0.6018, 0.6018, 0.7986);
    let uv2 = (rot_m * p.xz) / GRASS_TILE2_M;
    let l1 = dot(textureSample(t_grass, s_grass, uv1).rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let l2 = dot(textureSample(t_grass, s_grass, uv2).rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let detail = clamp(l1 / grass_mean_luma, 0.6, 1.4)
        * mix(1.0, clamp(l2 / grass_mean_luma, 0.75, 1.25), GRASS_TILE2_MIX);
    return base * mix(1.0, detail, GRASS_DETAIL_MIX);
}

@fragment
fn fs_pitch(in: PitchOut) -> @location(0) vec4<f32> {
    let cam_pos = frame.cam_pos_half_tan.xyz;
    let v = normalize(cam_pos - in.world_pos);
    let grass_mean = max(frame.viewport_grass_zone.z, 0.01);
    let zone = i32(round(frame.viewport_grass_zone.w));
    var albedo = turf_albedo(in.world_pos, v, grass_mean);
    let z_tint = danger_zone_tint(in.world_pos.xz, zone);
    albedo = mix(albedo, z_tint.rgb, z_tint.a);
    let line_a = danger_zone_line_cov(in.world_pos.xz, zone, frame.target_xz_time.xy);
    albedo = mix(albedo, LINE_ALBEDO, line_a);
    let hdr = albedo * irradiance(vec3<f32>(0.0, 1.0, 0.0));
    let mapped = tonemap_pbr_neutral(hdr);
    let dist_xz = length(in.world_pos.xz - cam_pos.xz);
    return vec4<f32>(apply_fog(mapped, dist_xz), 1.0);
}

@vertex
fn vs_shadow(@builtin(vertex_index) vid: u32) -> PitchOut {
    let xz = frame.target_xz_time.xy + quad_corner(vid, 45.0);
    let wp = vec3<f32>(xz.x, 0.002, xz.y);
    return PitchOut(frame.view_proj * vec4<f32>(wp, 1.0), wp);
}

fn player_shadow_alpha(p_xz: vec2<f32>, hips_xz: vec2<f32>, pelvis_h: f32) -> f32 {
    let k = clamp(1.0 - clamp(pelvis_h - 0.85, 0.0, 0.8) * 0.25, 0.65, 1.0);
    let sun_xz = -SUN_DIR.xz / SUN_DIR.y;
    let c = hips_xz + sun_xz * (pelvis_h * SHADOW_SUN_SHIFT);
    let ax = normalize(sun_xz);
    let d = p_xz - c;
    let along = dot(d, ax) / SHADOW_SUN_STRETCH;
    let across = dot(d, vec2<f32>(-ax.y, ax.x));
    let rho = length(vec2<f32>(along, across));
    let outer = SHADOW_OUTER_A * (1.0 - smoothstep(0.18 * k, 0.55 * k, rho));
    let core = (SHADOW_CORE_A - SHADOW_OUTER_A) * (1.0 - smoothstep(0.0, 0.32 * k, rho));
    return outer + core;
}

fn ball_shadow_alpha(p_xz: vec2<f32>, ball_xyz: vec3<f32>) -> f32 {
    let h = max(ball_xyz.y - 0.11, 0.0);
    let c = ball_xyz.xz + (-SUN_DIR.xz / SUN_DIR.y) * (h * SHADOW_SUN_SHIFT);
    let rad = min(0.18 + h * 0.07, 0.42);
    let a = 0.353 * (1.0 - min(h / 3.5, 0.75));
    let soft = mix(0.35, 0.05, min(h / 3.5, 1.0));
    return a * (1.0 - smoothstep(rad * soft, rad, distance(p_xz, c)));
}

@fragment
fn fs_shadow(in: PitchOut) -> @location(0) vec4<f32> {
    var total_a = 0.0;
    let n = min(shadows.counts.x, 32u);
    for (var i = 0u; i < n; i = i + 1u) {
        let s = shadows.actors[i];
        total_a += player_shadow_alpha(in.world_pos.xz, s.xy, s.z);
    }
    if (shadows.counts.y > 0u) {
        total_a += ball_shadow_alpha(in.world_pos.xz, shadows.ball_pos.xyz) * shadows.ball_pos.w;
    }
    let clamped = min(total_a, 0.6);
    if (clamped < 0.002) {
        discard;
    }
    return vec4<f32>(SHADOW_INK, clamped);
}

struct OverlayIn {
    @location(0) pos: vec3<f32>,
    @location(1) width_m: f32,
    @location(2) other: vec3<f32>,
    @location(3) side: f32,
    @location(4) color: vec4<f32>,
    @location(5) stroke: vec4<f32>,
    @location(6) dash: vec4<f32>,
};

struct OverlayOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) dash: vec4<f32>,
};

@vertex
fn vs_overlay(in: OverlayIn) -> OverlayOut {
    var clip_p = frame.view_proj * vec4<f32>(in.pos, 1.0);
    if (abs(in.side) >= 0.5) {
        let clip_o = frame.view_proj * vec4<f32>(in.other, 1.0);
        let vp = frame.viewport_grass_zone.xy;
        let ndc_p = clip_p.xy / max(clip_p.w, 0.001);
        let ndc_o = clip_o.xy / max(clip_o.w, 0.001);
        let tan_px = (ndc_o - ndc_p) * vp * 0.5 * in.stroke.z;
        let t_len = length(tan_px);
        let dir_px = select(vec2<f32>(1.0, 0.0), tan_px / t_len, t_len > 1e-4);
        let norm_px = vec2<f32>(-dir_px.y, dir_px.x);
        let px_per_m = (vp.y * 0.5) / (max(clip_p.w, 0.25) * frame.cam_pos_half_tan.w);
        let half_w_px = 0.5 * max(in.width_m * px_per_m, in.stroke.x) + in.stroke.y;
        clip_p.x += norm_px.x * (in.side * half_w_px * 2.0 / vp.x) * clip_p.w;
        clip_p.y += norm_px.y * (in.side * half_w_px * 2.0 / vp.y) * clip_p.w;
    }
    return OverlayOut(clip_p, in.color, in.dash);
}

@fragment
fn fs_overlay(in: OverlayOut) -> @location(0) vec4<f32> {
    if (in.dash.y > 0.0 && in.dash.z > 0.0) {
        let phase = in.dash.x - floor(in.dash.x / in.dash.y) * in.dash.y;
        if (phase > in.dash.z) {
            discard;
        }
    }
    return in.color;
}
