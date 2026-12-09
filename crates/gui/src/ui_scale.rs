//! Pure, deterministic UI zoom and reference-resolution auto-scaling model for FM27 Engine Tuner.
//!
//! All dimensions in `ui_scale` operate in GPUI **logical pixels** (`window.viewport_size()`),
//! never physical pixels, so Windows OS DPI scaling (`window.scale_factor()`) is never double-applied.

pub const REF_W: f32 = 1280.0;
pub const REF_H: f32 = 800.0;
pub const MIN_CANVAS_W: f32 = 1200.0;
pub const MIN_CANVAS_H: f32 = 740.0;
pub const BASE_REM_PX: f32 = 16.0;
pub const MIN_REM_PX: f32 = 14.0;
pub const MAX_REM_PX: f32 = 32.0;
pub const DEFAULT_AUTO_K: f32 = 0.65;
pub const DEFAULT_AUTO_MAX: f32 = 1.60;
pub const HYSTERESIS_REM_PX: f32 = 0.75;
pub const MIN_UI_ZOOM: f32 = 0.90;
pub const MAX_UI_ZOOM: f32 = 1.50;
pub const DEFAULT_UI_ZOOM: f32 = 1.00;
pub const ZOOM_STEPS: &[f32] = &[0.90, 1.00, 1.10, 1.20, 1.35, 1.50];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScaleOutput {
    /// Quantized integer rem size (`14.0..=32.0`) passed to `window.set_rem_size(px(rem_px))`.
    pub rem_px: f32,
    /// Exact effective scale factor (`rem_px / 16.0`, exact multiple of `0.0625`).
    pub effective_scale: f32,
    /// Window-adaptive auto-scaling multiplier (`1.0..=DEFAULT_AUTO_MAX`, never shrinks below `1.0`).
    pub auto_factor: f32,
    /// Uncapped desired multiplier (`clamp_ui_zoom(ui_zoom) * auto_factor`).
    pub target_scale: f32,
    /// Maximum multiplier that still preserves at least a `1200 × 740` logical design canvas.
    pub cap_scale: f32,
    /// `true` when the user/auto target exceeds the current window's capacity guard.
    pub window_capped: bool,
}

/// Sanitizes and clamps a manual UI zoom factor into `[0.90, 1.50]` (defaulting non-finite inputs to `1.00`).
pub fn clamp_ui_zoom(z: f32) -> f32 {
    if !z.is_finite() {
        DEFAULT_UI_ZOOM
    } else {
        z.clamp(MIN_UI_ZOOM, MAX_UI_ZOOM)
    }
}

/// Steps manual UI zoom up to the next discrete stop in `ZOOM_STEPS`.
pub fn step_zoom_up(z: f32) -> f32 {
    let cur = clamp_ui_zoom(z);
    for &step in ZOOM_STEPS {
        if step > cur + 1e-4 {
            return step;
        }
    }
    *ZOOM_STEPS.last().unwrap_or(&MAX_UI_ZOOM)
}

/// Steps manual UI zoom down to the previous discrete stop in `ZOOM_STEPS`.
pub fn step_zoom_down(z: f32) -> f32 {
    let cur = clamp_ui_zoom(z);
    for &step in ZOOM_STEPS.iter().rev() {
        if step < cur - 1e-4 {
            return step;
        }
    }
    *ZOOM_STEPS.first().unwrap_or(&MIN_UI_ZOOM)
}

/// Computes the quantized integer `rem_px` and effective UI scale for a given logical viewport.
///
/// - Never double-scales Windows OS DPI (`viewport_w`/`viewport_h` are already logical pixels).
/// - Guarantees `viewport_w / effective_scale >= 1200` and `viewport_h / effective_scale >= 740`
///   for all windows `>= 1200 × 740` by flooring the capacity guard `max_rem_px`.
/// - Applies `±0.75px` hysteresis during continuous window resizing (`force_immediate == false`)
///   without ever allowing a stale `prev_rem_px` to violate `max_rem_px`.
pub fn compute_scale(
    viewport_w: f32,
    viewport_h: f32,
    ui_zoom: f32,
    auto_scale: bool,
    prev_rem_px: Option<f32>,
    force_immediate: bool,
) -> ScaleOutput {
    let vw = if viewport_w.is_finite() && viewport_w > 0.0 {
        viewport_w
    } else {
        REF_W
    };
    let vh = if viewport_h.is_finite() && viewport_h > 0.0 {
        viewport_h
    } else {
        REF_H
    };

    let zoom = clamp_ui_zoom(ui_zoom);
    let fit = (vw / REF_W).min(vh / REF_H);
    let auto_factor = if auto_scale {
        (1.0 + DEFAULT_AUTO_K * (fit - 1.0)).clamp(1.0, DEFAULT_AUTO_MAX)
    } else {
        1.0
    };

    let target_scale = zoom * auto_factor;
    let cap_scale = (vw / MIN_CANVAS_W).min(vh / MIN_CANVAS_H);

    let max_rem_window = (BASE_REM_PX * cap_scale)
        .floor()
        .clamp(MIN_REM_PX, MAX_REM_PX);
    let desired_rem_global = (BASE_REM_PX * target_scale)
        .round()
        .clamp(MIN_REM_PX, MAX_REM_PX);
    let desired_rem = desired_rem_global.min(max_rem_window);

    let continuous_rem = (BASE_REM_PX * target_scale.min(cap_scale)).clamp(MIN_REM_PX, MAX_REM_PX);
    let rem_px = if !force_immediate
        && let Some(prev) = prev_rem_px
        && prev.is_finite()
        && prev >= MIN_REM_PX
        && prev <= max_rem_window
        && (continuous_rem - prev).abs() < HYSTERESIS_REM_PX
    {
        prev.round().clamp(MIN_REM_PX, max_rem_window)
    } else {
        desired_rem
    };

    ScaleOutput {
        rem_px,
        effective_scale: rem_px / BASE_REM_PX,
        auto_factor,
        target_scale,
        cap_scale,
        window_capped: desired_rem_global > max_rem_window,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_table_points_match_spec() {
        // 1280x800 default -> rem 16 (1.0x), unchanged
        let s_def = compute_scale(1280.0, 800.0, 1.0, true, None, true);
        assert_eq!(s_def.rem_px, 16.0);
        assert_eq!(s_def.effective_scale, 1.0);
        assert!(!s_def.window_capped);

        // 1080p@100% maximized (~1920x1009) -> rem 19 (1.1875x ≈ 1.19x)
        let s_1080 = compute_scale(1920.0, 1009.0, 1.0, true, None, true);
        assert_eq!(s_1080.rem_px, 19.0);
        assert!((s_1080.effective_scale - 1.1875).abs() < 1e-6);
        assert!(!s_1080.window_capped);

        // 1080p@125% maximized (~1536x807) -> rem 16 (1.0x, no DPI double-scaling)
        let s_125 = compute_scale(1536.0, 807.0, 1.0, true, None, true);
        assert_eq!(s_125.rem_px, 16.0);
        assert_eq!(s_125.effective_scale, 1.0);
        assert!(!s_125.window_capped);

        // 1440p@100% or 4K@150% maximized (~2560x1369) -> rem 23 (1.4375x ≈ 1.44x)
        let s_1440 = compute_scale(2560.0, 1369.0, 1.0, true, None, true);
        assert_eq!(s_1440.rem_px, 23.0);
        assert!((s_1440.effective_scale - 1.4375).abs() < 1e-6);
        assert!(!s_1440.window_capped);
    }

    #[test]
    fn dense_grid_property_never_violates_minimum_logical_canvas() {
        let widths = [
            1200.0_f32, 1240.0, 1280.0, 1366.0, 1440.0, 1536.0, 1600.0, 1680.0, 1920.0, 2048.0,
            2560.0, 3440.0, 3840.0,
        ];
        let heights = [
            740.0_f32, 768.0, 800.0, 807.0, 864.0, 900.0, 1009.0, 1080.0, 1200.0, 1369.0, 1440.0,
            2160.0,
        ];
        let prevs: Vec<Option<f32>> = std::iter::once(None)
            .chain((14..=32).map(|r| Some(r as f32)))
            .collect();

        for &w in &widths {
            for &h in &heights {
                for &z in ZOOM_STEPS {
                    for auto in [false, true] {
                        for &prev in &prevs {
                            for force in [false, true] {
                                let out = compute_scale(w, h, z, auto, prev, force);
                                assert!(
                                    out.rem_px >= MIN_REM_PX && out.rem_px <= MAX_REM_PX,
                                    "rem_px out of bounds: {out:?} for ({w}, {h}, {z}, {auto}, {prev:?}, {force})"
                                );
                                assert_eq!(out.rem_px, out.rem_px.round());
                                assert!(
                                    w / out.effective_scale >= MIN_CANVAS_W - 1e-3,
                                    "width canvas violation: {w}/{} = {} < 1200 for ({w}, {h}, {z}, {auto}, {prev:?}, {force})",
                                    out.effective_scale,
                                    w / out.effective_scale
                                );
                                assert!(
                                    h / out.effective_scale >= MIN_CANVAS_H - 1e-3,
                                    "height canvas violation: {h}/{} = {} < 740 for ({w}, {h}, {z}, {auto}, {prev:?}, {force})",
                                    out.effective_scale,
                                    h / out.effective_scale
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn hysteresis_holds_within_threshold_and_yields_to_window_cap_or_manual() {
        // Slight resize from 1280x800 (rem=16) to 1350x844 (continuous rem ≈ 16.57, delta < 0.75) holds 16
        let held = compute_scale(1350.0, 844.0, 1.0, true, Some(16.0), false);
        assert_eq!(held.rem_px, 16.0);

        // Same resize with force_immediate=true snaps immediately to rounded 17
        let forced = compute_scale(1350.0, 844.0, 1.0, true, Some(16.0), true);
        assert_eq!(forced.rem_px, 17.0);

        // Larger resize past ±0.75px threshold (1400x875 -> continuous rem ≈ 16.98) switches to 17
        let crossed = compute_scale(1400.0, 875.0, 1.0, true, Some(16.0), false);
        assert_eq!(crossed.rem_px, 17.0);

        // Shrinking window immediately drops prev_rem_px if it would violate max_rem_px
        // At 1200x740, max_rem_px = 16; prev = 19 must immediately drop to 16 even with force_immediate=false
        let shrunk = compute_scale(1200.0, 740.0, 1.0, true, Some(19.0), false);
        assert_eq!(shrunk.rem_px, 16.0);
    }

    #[test]
    fn window_capped_sets_on_small_window_and_clears_when_enlarged() {
        // zoom=1.5 at 1280x800 wants rem 24, capped at max_rem_px=17
        let small = compute_scale(1280.0, 800.0, 1.50, true, None, true);
        assert_eq!(small.rem_px, 17.0);
        assert!(small.window_capped);

        // Enlarging to 2560x1369 with auto_scale=false gives max_rem_window=29 >= desired 24 -> uncapped!
        let large_manual = compute_scale(2560.0, 1369.0, 1.50, false, Some(small.rem_px), false);
        assert_eq!(large_manual.rem_px, 24.0);
        assert!(!large_manual.window_capped);

        // Rounding-boundary case: 1440x900 @ z=1.10 auto=true -> desired_rem_global=19 == max_rem_window=19 (not capped)
        let round_eq = compute_scale(1440.0, 900.0, 1.10, true, None, true);
        assert_eq!(round_eq.rem_px, 19.0);
        assert!(!round_eq.window_capped);

        // Global MAX_REM_PX=32 ceiling case: 3840x2076 @ z=1.40 auto=true -> both clamp to 32 (global cap, not window cap)
        let global_cap = compute_scale(3840.0, 2076.0, 1.40, true, None, true);
        assert_eq!(global_cap.rem_px, 32.0);
        assert!(!global_cap.window_capped);

        // Genuine window-capacity cap: 1280x800 @ z=1.20 auto=true -> desired 19 > max_rem_window 17
        let genuine_cap = compute_scale(1280.0, 800.0, 1.20, true, None, true);
        assert_eq!(genuine_cap.rem_px, 17.0);
        assert!(genuine_cap.window_capped);
    }

    #[test]
    fn zoom_stepping_and_sanitization_are_monotonic_and_safe() {
        assert_eq!(clamp_ui_zoom(f32::NAN), 1.0);
        assert_eq!(clamp_ui_zoom(f32::INFINITY), 1.0);
        assert_eq!(clamp_ui_zoom(-5.0), 0.90);
        assert_eq!(clamp_ui_zoom(9.0), 1.50);

        let mut z = ZOOM_STEPS[0];
        let mut up_seq = vec![z];
        for _ in 0..10 {
            let next = step_zoom_up(z);
            if (next - z).abs() < 1e-6 {
                break;
            }
            up_seq.push(next);
            z = next;
        }
        assert_eq!(up_seq.as_slice(), ZOOM_STEPS);

        let mut down_seq = vec![z];
        for _ in 0..10 {
            let prev = step_zoom_down(z);
            if (prev - z).abs() < 1e-6 {
                break;
            }
            down_seq.push(prev);
            z = prev;
        }
        down_seq.reverse();
        assert_eq!(down_seq.as_slice(), ZOOM_STEPS);
    }
}
