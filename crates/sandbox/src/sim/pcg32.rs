//! Bit-exact 64-bit PCG32-XSH-RR PRNG, Lemire bounded integer sampler,
//! Box-Muller Gaussian sampler, and native angle/rounding primitives matching
//! FM27 `27.2.0` (`game_plugin.dll`).

use fm27_tuner_core::Lang;

/// Verified PCG32 LCG multiplier (`0x5851f42d4c957f2d`).
pub const PCG_MULT: u64 = 6_364_136_223_846_793_005;

/// Default PCG32 initial state matching the JS reference oracle.
pub const DEFAULT_SEED: u64 = 0x853c_49e6_748f_ea9b;

/// Default PCG32 stream increment matching the JS reference oracle.
pub const DEFAULT_INC: u64 = 0xda3e_39cb_94b9_5bdb;

/// Shared 5-language static text container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocText {
    pub zh_tw: &'static str,
    pub zh_cn: &'static str,
    pub en: &'static str,
    pub ko: &'static str,
    pub ja: &'static str,
}

impl LocText {
    /// Constructs a 5-language static text bundle.
    pub const fn new(
        zh_tw: &'static str,
        zh_cn: &'static str,
        en: &'static str,
        ko: &'static str,
        ja: &'static str,
    ) -> Self {
        Self { zh_tw, zh_cn, en, ko, ja }
    }

    /// Resolves the localized string for `lang`.
    #[inline]
    pub const fn get(self, lang: Lang) -> &'static str {
        match lang {
            Lang::ZhTw => self.zh_tw,
            Lang::ZhCn => self.zh_cn,
            Lang::En => self.en,
            Lang::Ko => self.ko,
            Lang::Ja => self.ja,
        }
    }
}

/// Owned 5-language display labels attached to a clip candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipLabels {
    pub zh_tw: String,
    pub zh_cn: String,
    pub en: String,
    pub ko: String,
    pub ja: String,
}

impl ClipLabels {
    /// Constructs a 5-language clip label bundle.
    pub fn new(zh_tw: &str, zh_cn: &str, en: &str, ko: &str, ja: &str) -> Self {
        Self {
            zh_tw: zh_tw.to_string(),
            zh_cn: zh_cn.to_string(),
            en: en.to_string(),
            ko: ko.to_string(),
            ja: ja.to_string(),
        }
    }

    /// Resolves the localized clip label for `lang`.
    pub fn get(&self, lang: Lang) -> &str {
        match lang {
            Lang::ZhTw => &self.zh_tw,
            Lang::ZhCn => &self.zh_cn,
            Lang::En => &self.en,
            Lang::Ko => &self.ko,
            Lang::Ja => &self.ja,
        }
    }
}

/// Selects one localized `&'static str` for `lang`.
#[inline]
pub const fn pick_lang(
    lang: Lang,
    zh_tw: &'static str,
    zh_cn: &'static str,
    en: &'static str,
    ko: &'static str,
    ja: &'static str,
) -> &'static str {
    match lang {
        Lang::ZhTw => zh_tw,
        Lang::ZhCn => zh_cn,
        Lang::En => en,
        Lang::Ko => ko,
        Lang::Ja => ja,
    }
}

/// Bit-exact 64-bit PCG32-XSH-RR generator matching `game_plugin.dll`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pcg32 {
    pub state: u64,
    pub inc: u64,
}

impl Default for Pcg32 {
    fn default() -> Self {
        Self::new(DEFAULT_SEED, DEFAULT_INC)
    }
}

impl Pcg32 {
    /// Creates a PCG32 generator with exact `(state, inc | 1)` without advancing state.
    #[inline]
    pub const fn new(seed: u64, inc: u64) -> Self {
        Self { state: seed, inc: inc | 1 }
    }

    /// Resets the internal 64-bit state while keeping `inc`.
    #[inline]
    pub fn set_state(&mut self, state: u64) {
        self.state = state;
    }

    /// Generates the next uniform `u32` via PCG32-XSH-RR.
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(PCG_MULT).wrapping_add(self.inc);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    /// Lemire multiply-high bounded uniform integer in `0..n` (`0` when `n == 0`).
    #[inline]
    pub fn bound(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        ((u64::from(self.next_u32()) * u64::from(n)) >> 32) as u32
    }

    /// Signed convenience wrapper around [`Self::bound`] returning `0` when `n <= 0`.
    #[inline]
    pub fn bound_i32(&mut self, n: i32) -> i32 {
        if n <= 0 {
            0
        } else {
            self.bound(n as u32) as i32
        }
    }

    /// Uniform `f64` in `[0.0, 1.0)` computed as `next_u32() / 2^32`.
    #[inline]
    pub fn next_float(&mut self) -> f64 {
        f64::from(self.next_u32()) / 4_294_967_296.0
    }

    /// Standard normal sample via Box-Muller transform matching the JS oracle.
    #[inline]
    pub fn next_normal(&mut self) -> f64 {
        let u1 = self.next_float().max(1e-12);
        let u2 = self.next_float();
        (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
    }
}

/// Half-away-from-zero integer rounding matching native `roundA`.
#[inline]
pub fn round_a(x: f64) -> i32 {
    (if x >= 0.0 { x + 0.5 } else { x - 0.5 }).trunc() as i32
}

/// Wraps an angle in radians into `[-PI, PI]` in bounded $O(1)$ time.
#[inline]
pub fn wrap_pi(mut r: f64) -> f64 {
    if !r.is_finite() {
        return 0.0;
    }
    if r.abs() <= 16.0 * std::f64::consts::TAU {
        while r > std::f64::consts::PI {
            r -= std::f64::consts::TAU;
        }
        while r < -std::f64::consts::PI {
            r += std::f64::consts::TAU;
        }
        return r;
    }
    let w = (r + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
    if w == -std::f64::consts::PI && r > 0.0 {
        std::f64::consts::PI
    } else {
        w
    }
}

/// Signed shortest angular difference `b - a` in `[-PI, PI]`.
#[inline]
pub fn angle_diff(a: f64, b: f64) -> f64 {
    wrap_pi(b - a)
}

/// FM27 motion-matcher heading angle `atan2(-x, y)` wrapped to `[-PI, PI]`.
#[inline]
pub fn angle_from_dir(x: f64, y: f64) -> f64 {
    wrap_pi((-x).atan2(y))
}

/// Unsigned shortest angular distance in degrees in `[0, 180]`.
#[inline]
pub fn shortest_angle_deg(a: f64, b: f64) -> f64 {
    let mut d = (a - b).rem_euclid(360.0).abs();
    if d > 180.0 {
        d = 360.0 - d;
    }
    d
}

/// Wraps an angle in degrees into `(-180, 180]`, preserving `+180` for positive inputs.
#[inline]
pub fn wrap_angle_deg(deg: f64) -> f64 {
    let mut a = (deg + 180.0).rem_euclid(360.0) - 180.0;
    if a == -180.0 && deg > 0.0 {
        a = 180.0;
    }
    a
}

/// Rounds `val` to `decimals` decimal places (`1..=5`).
#[inline]
pub fn round_dec(val: f64, decimals: u32) -> f64 {
    if !val.is_finite() {
        return 0.0;
    }
    let scale = 10_f64.powi(decimals as i32);
    (val * scale).round() / scale
}

/// Formats a `u64` PPM bitmask as lowercase hex (`0x...`).
pub fn format_ppm_hex(mask: u64) -> String {
    format!("0x{mask:x}")
}

/// Parses a decimal or `0x`-prefixed hex PPM bitmask string, defaulting to `0`.
pub fn parse_ppm_hex(raw: &str) -> u64 {
    let s = raw.trim();
    if s.is_empty() {
        return 0;
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).unwrap_or(0)
    } else {
        s.parse::<u64>().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcg32_default_sequence_matches_known_prefix() {
        let mut rng = Pcg32::default();
        assert_eq!(
            [rng.next_u32(), rng.next_u32(), rng.next_u32()],
            [355_248_013, 41_705_475, 3_406_281_715]
        );
        assert_eq!([rng.bound(100), rng.bound(100_000), rng.bound(50)], [97, 11_266, 32]);
        let z = rng.next_normal();
        assert!((z - 1.321_100_287_514).abs() < 1e-11, "got {z}");
    }

    #[test]
    fn angle_helpers_handle_boundaries() {
        assert!((shortest_angle_deg(350.0, 10.0) - 20.0).abs() < 1e-9);
        assert!((wrap_angle_deg(180.0) - 180.0).abs() < 1e-9);
        assert!((wrap_angle_deg(-180.0) + 180.0).abs() < 1e-9);
        assert_eq!(round_a(2.5), 3);
        assert_eq!(round_a(-2.5), -3);
        assert_eq!(parse_ppm_hex("0x800000000"), 1u64 << 35);
        assert_eq!(wrap_pi(f64::NAN), 0.0);
        assert_eq!(wrap_pi(f64::INFINITY), 0.0);
        assert!(wrap_pi(1e20).abs() <= std::f64::consts::PI);
    }
}
