use gpui::{BoxShadow, Hsla, Pixels, Rems, Window, point, px, rems, rgb, rgba};

/// Approved Pitch Daylight (Style A) color tokens from `tokens.css`.
#[allow(dead_code)]
pub mod tok {
    // Daylight surface hierarchy
    pub const BG: u32 = 0xF6F8F6;
    pub const SURFACE: u32 = 0xFFFFFF;
    pub const SURFACE_SUBTLE: u32 = 0xFAFBF9;
    pub const RAIL: u32 = 0xEDF2EE;
    pub const FILL: u32 = 0xE4EBE6;
    pub const CODE_BG: u32 = 0xF1F5F2;

    // Hairline structural dividers & borders
    pub const LINE: u32 = 0xD6DFD9;
    pub const LINE_STRONG: u32 = 0xB9C7BF;

    // Text hierarchy (WCAG AA >= 4.5:1 on white & BG)
    pub const INK: u32 = 0x102019;
    pub const MUTED: u32 = 0x4A5D54;
    pub const SUBTLE: u32 = 0x62756C;

    // Primary accent: British turf green
    pub const PRIMARY: u32 = 0x176B46;
    pub const PRIMARY_HOVER: u32 = 0x12583A;
    pub const PRIMARY_PRESS: u32 = 0x0E472E;
    pub const PRIMARY_INK: u32 = 0xFFFFFF;
    pub const PRIMARY_SOFT: u32 = 0xE3F0E8;

    // Semantic boost / nerf / roll / status
    pub const BOOST: u32 = 0xC26D1F;
    pub const BOOST_INK: u32 = 0x9A520F;
    pub const BOOST_SOFT: u32 = 0xF7EBDD;

    pub const NERF: u32 = 0x2563A6;
    pub const NERF_INK: u32 = 0x1D4F87;
    pub const NERF_SOFT: u32 = 0xE6EFF8;

    pub const ROLL: u32 = 0x6F48A8;
    pub const ROLL_INK: u32 = 0x5A3691;
    pub const ROLL_SOFT: u32 = 0xF1EBF8;

    pub const WARN: u32 = 0xB45309;
    pub const ERR: u32 = 0xC81E1E;
    pub const ERR_SOFT: u32 = 0xFDE8E8;

    // Reference bars & tracks
    pub const GHOST: u32 = 0xB4C1BA;
    pub const GHOST_INK: u32 = 0x6A7A72;
    pub const TRACK: u32 = 0xDCE5DF;
    pub const GRID: u32 = 0xE4ECE7;

    // Translucent chart tints (0xRRGGBBAA)
    pub const BOOST_AREA_A: u32 = 0xC26D1F18;
    pub const NERF_AREA_A: u32 = 0x2563A618;
    pub const OVERFLOW_BAND_A: u32 = 0xC81E1E14;
    pub const PIVOT_LINE_A: u32 = 0x176B4644;

    // Floating dark-ink toast
    pub const TOAST_BG: u32 = 0x102019;
    pub const TOAST_INK: u32 = 0xFFFFFF;

    pub const TURF_LIGHT: u32 = 0x5E9C6B;
    pub const TURF_DARK: u32 = 0x538F60;
    pub const TURF_HAZE_A: u32 = 0xF6F8F633;
    pub const PITCH_LINE_A: u32 = 0xFFFFFFC7;
    pub const PITCH_GRID_A: u32 = 0xFFFFFF2E;
    pub const TURF_SHADOW_A: u32 = 0x0B1F1452;
    pub const TURF_SHADOW_CORE_A: u32 = 0x0B1F1473;

    pub const KIT_OUTLINE: u32 = 0x102019;
    pub const SKIN: u32 = 0xC99A74;
    pub const BOOT: u32 = 0x1B211E;
    pub const KIT_VAN_JERSEY: u32 = 0x7DB4E3;
    pub const KIT_VAN_SHORTS: u32 = 0x1E3A66;
    pub const KIT_TUN_JERSEY: u32 = 0x0F7A5C;
    pub const KIT_TUN_SHORTS: u32 = 0xF5F3EA;
    pub const GOLD: u32 = 0xE3A82B;
    pub const AURA_A: u32 = 0xE3A82B59;
    pub const AURA_OUTER_A: u32 = 0xE3A82B24;
    pub const KIT_DEF_JERSEY: u32 = 0xB91C1C;
    pub const KIT_DEF_SHORTS: u32 = 0x334155;

    pub const BALL: u32 = 0xFFFFFF;
    pub const BALL_ARC_A: u32 = 0xFFFFFFCC;
    pub const BALL_ARC_GROUND_A: u32 = 0x0B1F1440;

    pub const VETO_FILL_A: u32 = 0xC81E1E38;
    pub const VETO_EDGE_A: u32 = 0xC81E1EB3;
    pub const CONE45_FILL_A: u32 = 0xB91C1C1A;
    pub const CONE45_EDGE_A: u32 = 0xB91C1C80;
    pub const REAR110_FILL_A: u32 = 0x6F48A81F;
    pub const REAR110_EDGE_A: u32 = 0x6F48A880;
    pub const PRESSURE_A: u32 = 0x10201966;
    pub const STAGE_CHIP_A: u32 = 0xFFFFFFEB;

    pub const DEF_INK: u32 = 0x9F1717;
    pub const DEF_SOFT: u32 = 0xFBEAEA;
    pub const GOLD_INK: u32 = 0x7A5500;
    pub const GOLD_SOFT: u32 = 0xFBF1D9;
}

#[allow(dead_code)]
pub const FONT_EN: &str = "Segoe UI";
#[allow(dead_code)]
pub const FONT_ZH_TW: &str = "Microsoft JhengHei UI";
#[allow(dead_code)]
pub const FONT_ZH_CN: &str = "Microsoft YaHei UI";
#[allow(dead_code)]
pub const FONT_KO: &str = "Malgun Gothic";
#[allow(dead_code)]
pub const FONT_JA: &str = "Yu Gothic UI";
pub const FONT_MONO: &str = "Cascadia Mono";

pub fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn ca(hex_rgba: u32) -> Hsla {
    rgba(hex_rgba).into()
}

/// Converts a 16px-baseline design pixel value into `Rems` so GPUI scales it uniformly with `window.rem_size()`.
#[inline]
pub fn u(v: f32) -> Rems {
    rems(v / 16.0)
}

/// Returns the active UI scale factor relative to GPUI's 16px base rem size.
#[inline]
pub fn rem_scale(window: &Window) -> f32 {
    (f32::from(window.rem_size()) / 16.0).max(0.5)
}

/// Scales a raw pixel metric by `scale` for GPUI APIs that require `Pixels` (e.g. `BoxShadow`, canvas, tooltips).
#[inline]
pub fn spx(v: f32, scale: f32) -> Pixels {
    px(v * scale)
}

pub fn floating_shadow_scaled(scale: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: ca(0x10201929),
        offset: point(px(0.), spx(8., scale)),
        blur_radius: spx(24., scale),
        spread_radius: px(0.),
    }]
}

pub fn fmt_minus_int(v: i32) -> String {
    if v < 0 {
        format!("−{}", v.abs())
    } else {
        format!("{v}")
    }
}

#[allow(dead_code)]
pub fn fmt_minus_f64(v: f64, decimals: usize) -> String {
    if v < -1e-9 {
        format!("−{:.prec$}", v.abs(), prec = decimals)
    } else {
        format!("{:.prec$}", v.abs(), prec = decimals)
    }
}

#[allow(dead_code)]
pub fn fmt_signed_f1(v: f64) -> String {
    if v > 0.05 {
        format!("+{:.1}", v)
    } else if v < -0.05 {
        format!("−{:.1}", v.abs())
    } else {
        "±0".to_string()
    }
}
