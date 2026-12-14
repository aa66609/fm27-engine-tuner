use gpui::{BoxShadow, Hsla, Pixels, Rems, Window, point, px, rems, rgb, rgba};
use std::cell::Cell;

/// Global GUI color appearance mode (`Pitch Daylight` vs `Pitch Cinema Dark`).
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

impl ThemeMode {
    /// Serialized lowercase identifier stored in `settings.json`.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Parses a persisted theme string (`"light"` or `"dark"`).
    pub fn from_code(raw: &str) -> Option<Self> {
        let t = raw.trim();
        if t.eq_ignore_ascii_case("light") {
            Some(Self::Light)
        } else if t.eq_ignore_ascii_case("dark") {
            Some(Self::Dark)
        } else {
            None
        }
    }

    /// Flips between `Light` and `Dark`.
    pub const fn toggle(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }

    /// Returns `true` when dark mode is active.
    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

thread_local! {
    static ACTIVE_THEME: Cell<ThemeMode> = const { Cell::new(ThemeMode::Light) };
}

/// Returns the active UI thread's theme mode.
#[inline]
pub fn active_theme() -> ThemeMode {
    ACTIVE_THEME.with(Cell::get)
}

/// Updates the active UI thread's theme mode at the start of root rendering.
#[inline]
pub fn set_active_theme(mode: ThemeMode) {
    ACTIVE_THEME.with(|cell| cell.set(mode));
}

/// Approved Pitch Daylight / Pitch Cinema Dark semantic color tokens matching `tokens.css`.
/// Upper-byte tags disambiguate identical light hex values (`SURFACE`, `PRIMARY_INK`, `TOAST_INK`, `INK`, `TOAST_BG`)
/// while leaving physical 2.5D turf/kit tokens (`KIT_OUTLINE`, `BALL`) as raw 24-bit RGB.
#[allow(dead_code)]
pub mod tok {
    pub const BG: u32 = 0xF6F8F6;
    pub const SURFACE: u32 = 0x03FF_FFFF;
    pub const SURFACE_SUBTLE: u32 = 0xFAFBF9;
    pub const RAIL: u32 = 0xEDF2EE;
    pub const FILL: u32 = 0xE4EBE6;
    pub const CODE_BG: u32 = 0xF1F5F2;
    pub const THEATER_BG: u32 = 0xEBF2EC;

    pub const LINE: u32 = 0xD6DFD9;
    pub const LINE_STRONG: u32 = 0xB9C7BF;

    pub const INK: u32 = 0x0210_2019;
    pub const MUTED: u32 = 0x4A5D54;
    pub const SUBTLE: u32 = 0x62756C;

    pub const PRIMARY: u32 = 0x176B46;
    pub const PRIMARY_HOVER: u32 = 0x12583A;
    pub const PRIMARY_PRESS: u32 = 0x0E472E;
    pub const PRIMARY_INK: u32 = 0x01FF_FFFF;
    pub const PRIMARY_SOFT: u32 = 0xE3F0E8;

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

    pub const GHOST: u32 = 0xB4C1BA;
    pub const GHOST_INK: u32 = 0x6A7A72;
    pub const TRACK: u32 = 0xDCE5DF;
    pub const GRID: u32 = 0xE4ECE7;

    pub const BOOST_AREA_A: u32 = 0xC26D1F18;
    pub const NERF_AREA_A: u32 = 0x2563A618;
    pub const OVERFLOW_BAND_A: u32 = 0xC81E1E14;
    pub const PIVOT_LINE_A: u32 = 0x176B4644;
    pub const PRIMARY_ANN_A: u32 = 0x176B4699;
    pub const SCROLL_THUMB_HOVER_A: u32 = 0x176B4688;
    pub const WARN_COUNTDOWN_A: u32 = 0xFFFFFF24;
    pub const TOAST_BODY_A: u32 = 0xFFFFFFE6;
    pub const RADAR_RING_A: u32 = 0xE3F0E855;
    pub const SCRIM_A: u32 = 0x10201948;
    pub const GLASS_BG_A: u32 = 0xFFFFFFE2;
    pub const GLASS_STRONG_A: u32 = 0xFFFFFFF2;
    pub const GLASS_BORDER_A: u32 = 0x10201924;

    pub const TOAST_BG: u32 = 0x0110_2019;
    pub const TOAST_INK: u32 = 0x02FF_FFFF;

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
    pub const AURA_STAR_A: u32 = 0xE3A82B59;
    pub const AURA_HERO_A: u32 = 0xE3A82B24;
    pub const AURA_A: u32 = AURA_STAR_A;
    pub const AURA_OUTER_A: u32 = AURA_HERO_A;
    pub const KIT_DEF_JERSEY: u32 = 0xB91C1C;
    pub const KIT_DEF_SHORTS: u32 = 0x334155;

    pub const BALL: u32 = 0xFFFFFF;
    pub const BALL_ARC_A: u32 = 0xFFFFFFCC;
    pub const BALL_ARC_GROUND_A: u32 = 0x0B1F1440;

    pub const VETO_FILL_A: u32 = 0xC81E1E38;
    pub const VETO_STROKE_A: u32 = 0xC81E1EB3;
    pub const VETO_EDGE_A: u32 = VETO_STROKE_A;
    pub const CONE45_FILL_A: u32 = 0xB91C1C1A;
    pub const CONE45_STROKE_A: u32 = 0xB91C1C80;
    pub const CONE45_EDGE_A: u32 = CONE45_STROKE_A;
    pub const REAR110_FILL_A: u32 = 0x6F48A81F;
    pub const REAR110_STROKE_A: u32 = 0x6F48A880;
    pub const REAR110_EDGE_A: u32 = REAR110_STROKE_A;
    pub const PRESSURE_A: u32 = 0x10201966;
    pub const STAGE_CHIP_A: u32 = 0xFFFFFFEB;
    pub const SCROLL_THUMB_A: u32 = 0x16221C38;

    pub const DEF_INK: u32 = 0x9F1717;
    pub const DEF_SOFT: u32 = 0xFBEAEA;
    pub const GOLD_INK: u32 = 0x7A5500;
    pub const GOLD_SOFT: u32 = 0xFBF1D9;
}

/// Resolves a semantic RGB token for an explicit [`ThemeMode`] into raw 24-bit `0xRRGGBB`.
pub const fn resolve_rgb_for(token: u32, mode: ThemeMode) -> u32 {
    match mode {
        ThemeMode::Light => token & 0x00FF_FFFF,
        ThemeMode::Dark => match token {
            tok::BG => 0x0A1410,
            tok::SURFACE => 0x111F19,
            tok::SURFACE_SUBTLE => 0x15261E,
            tok::RAIL => 0x0E1A15,
            tok::FILL => 0x1A2D24,
            tok::CODE_BG => 0x12211A,
            tok::THEATER_BG => 0x07100C,
            tok::LINE => 0x243930,
            tok::LINE_STRONG => 0x365045,
            tok::INK => 0xEEF4F0,
            tok::MUTED => 0xA3B8AE,
            tok::SUBTLE => 0x789085,
            tok::PRIMARY => 0x28AD75,
            tok::PRIMARY_HOVER => 0x33BF85,
            tok::PRIMARY_PRESS => 0x178255,
            tok::PRIMARY_INK => 0x07150F,
            tok::PRIMARY_SOFT => 0x122C21,
            tok::BOOST => 0xE68A35,
            tok::BOOST_INK => 0xFFBE7A,
            tok::BOOST_SOFT => 0x332516,
            tok::NERF => 0x5B9BF0,
            tok::NERF_INK => 0x9AC4FF,
            tok::NERF_SOFT => 0x152940,
            tok::ROLL => 0xA982E6,
            tok::ROLL_INK => 0xD2BAFF,
            tok::ROLL_SOFT => 0x271C3A,
            tok::WARN => 0xF59E0B,
            tok::ERR => 0xF87171,
            tok::ERR_SOFT => 0x3A1919,
            tok::GHOST => 0x475C52,
            tok::GHOST_INK => 0x8CA398,
            tok::TRACK => 0x1E3329,
            tok::GRID => 0x1B2D25,
            tok::TOAST_BG => 0x1B3127,
            tok::TOAST_INK => 0xEEF4F0,
            tok::DEF_INK => 0xFCA5A5,
            tok::DEF_SOFT => 0x3A191B,
            tok::GOLD => 0xF2BC46,
            tok::GOLD_INK => 0xFDE09A,
            tok::GOLD_SOFT => 0x342914,
            other => other & 0x00FF_FFFF,
        },
    }
}

/// Resolves a semantic translucent RGBA token (`0xRRGGBBAA`) for an explicit [`ThemeMode`].
pub const fn resolve_rgba_for(token: u32, mode: ThemeMode) -> u32 {
    match mode {
        ThemeMode::Light => token,
        ThemeMode::Dark => match token {
            tok::STAGE_CHIP_A => 0x0E1A15E4,
            tok::GLASS_BG_A => 0x0E1A15DC,
            tok::GLASS_STRONG_A => 0x111F19ED,
            tok::GLASS_BORDER_A => 0xEEF4F026,
            tok::SCRIM_A => 0x04090796,
            tok::BOOST_AREA_A => 0xE68A3528,
            tok::NERF_AREA_A => 0x5B9BF028,
            tok::OVERFLOW_BAND_A => 0xF8717126,
            tok::PIVOT_LINE_A => 0x22A06B66,
            tok::PRIMARY_ANN_A => 0x28AD75AA,
            tok::SCROLL_THUMB_HOVER_A => 0x28AD7599,
            tok::WARN_COUNTDOWN_A => 0x07150F28,
            tok::TOAST_BODY_A => 0xEEF4F0E6,
            tok::VETO_FILL_A => 0xF8717140,
            tok::VETO_STROKE_A => 0xF87171D9,
            tok::CONE45_FILL_A => 0xFCA5A524,
            tok::CONE45_STROKE_A => 0xFCA5A5A6,
            tok::REAR110_FILL_A => 0xA982E633,
            tok::REAR110_STROKE_A => 0xD2BAFFAA,
            tok::PRESSURE_A => 0xEEF4F080,
            tok::AURA_STAR_A => 0xF2BC4666,
            tok::AURA_HERO_A => 0xF2BC4633,
            tok::RADAR_RING_A => 0x22A06B38,
            tok::TURF_HAZE_A => 0x0A141044,
            tok::SCROLL_THUMB_A => 0xEEF4F030,
            other => other,
        },
    }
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
#[cfg(target_os = "macos")]
pub const FONT_MONO: &str = "Menlo";
#[cfg(not(target_os = "macos"))]
pub const FONT_MONO: &str = "Cascadia Mono";

pub fn c(hex: u32) -> Hsla {
    rgb(resolve_rgb_for(hex, active_theme())).into()
}

pub fn ca(hex_rgba: u32) -> Hsla {
    rgba(resolve_rgba_for(hex_rgba, active_theme())).into()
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
    let shadow_col = if active_theme().is_dark() { 0x0000_007A } else { 0x1020_1929 };
    vec![BoxShadow {
        color: rgba(shadow_col).into(),
        offset: point(px(0.), spx(8., scale)),
        blur_radius: spx(24., scale),
        spread_radius: px(0.),
    }]
}

pub fn fmt_minus_int(v: i32) -> String {
    if v < 0 { format!("−{}", v.abs()) } else { format!("{v}") }
}

#[allow(dead_code)]
pub fn fmt_minus_f64(v: f64, decimals: usize) -> String {
    if v < -1e-9 { format!("−{:.prec$}", v.abs(), prec = decimals) } else { format!("{:.prec$}", v.abs(), prec = decimals) }
}

#[allow(dead_code)]
pub fn fmt_signed_f1(v: f64) -> String {
    if v > 0.05 { format!("+{:.1}", v) } else if v < -0.05 { format!("−{:.1}", v.abs()) } else { "±0".to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annotations_scroll_hover_and_radar_follow_appearance() {
        for (token, dark) in [(tok::PRIMARY_ANN_A, 0x28AD75AA), (tok::SCROLL_THUMB_HOVER_A, 0x28AD7599), (tok::CONE45_FILL_A, 0xFCA5A524)] {
            assert_eq!(resolve_rgba_for(token, ThemeMode::Light), token);
            assert_eq!(resolve_rgba_for(token, ThemeMode::Dark), dark);
            assert_ne!(dark, token);
        }
    }

    fn contrast(fg: u32, bg: u32, mode: ThemeMode) -> f64 {
        let luminance = |token| {
            let rgb = resolve_rgb_for(token, mode);
            let linear = |shift: u32| {
                let c = f64::from((rgb >> shift) & 255) / 255.0;
                if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
        };
        let (a, b) = (luminance(fg), luminance(bg));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn jersey_and_pod_letters_meet_wcag_aa_in_both_themes() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            for kit in [tok::PRIMARY, tok::NERF] {
                let ratio = contrast(tok::PRIMARY_INK, kit, mode);
                assert!(ratio >= 4.5, "{mode:?} kit {kit:06X} contrast {ratio:.3}:1");
            }
        }
    }

    #[test]
    fn frame_and_seed_labels_meet_wcag_aa_on_soft_surfaces() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            for bg in [tok::GOLD_SOFT, tok::PRIMARY_SOFT] {
                let ratio = contrast(tok::MUTED, bg, mode);
                assert!(ratio >= 4.5, "{mode:?} muted on {bg:06X} contrast {ratio:.3}:1");
            }
        }
    }

    #[test]
    fn dark_selected_pill_meets_wcag_aa_for_normal_text() {
        let ratio = contrast(tok::PRIMARY, tok::PRIMARY_SOFT, ThemeMode::Dark);
        assert!(ratio >= 4.5, "selected pill contrast {ratio:.3}:1");
    }

    #[test]
    fn theme_tokens_resolve_distinctly_for_light_and_dark_without_collisions() {
        assert_eq!(resolve_rgb_for(tok::SURFACE, ThemeMode::Light), 0xFFFFFF);
        assert_eq!(resolve_rgb_for(tok::SURFACE, ThemeMode::Dark), 0x111F19);
        assert_eq!(resolve_rgb_for(tok::PRIMARY_INK, ThemeMode::Light), 0xFFFFFF);
        assert_eq!(resolve_rgb_for(tok::PRIMARY_INK, ThemeMode::Dark), 0x07150F);
        assert_eq!(resolve_rgb_for(tok::TOAST_INK, ThemeMode::Dark), 0xEEF4F0);
        assert_eq!(resolve_rgb_for(tok::BALL, ThemeMode::Dark), 0xFFFFFF);
        assert_eq!(resolve_rgb_for(tok::INK, ThemeMode::Light), 0x102019);
        assert_eq!(resolve_rgb_for(tok::INK, ThemeMode::Dark), 0xEEF4F0);
        assert_eq!(resolve_rgb_for(tok::TOAST_BG, ThemeMode::Dark), 0x1B3127);
        assert_eq!(resolve_rgb_for(tok::KIT_OUTLINE, ThemeMode::Dark), 0x102019);
        assert_eq!(ThemeMode::from_code("DARK"), Some(ThemeMode::Dark));
        assert_eq!(ThemeMode::from_code("light"), Some(ThemeMode::Light));
        assert_eq!(ThemeMode::Light.toggle(), ThemeMode::Dark);
    }
}
