//! Standalone Hero Mode (`heroes.cfg`) configuration, strict parser, validator,
//! and serializer for FM27 Engine Tuner (`27.2.0+2531741`).
//!
//! Architectural invariants (verified across 3-vendor RE & cross-audit):
//! - Lives in a **separate sibling file** `heroes.cfg` next to `levers.cfg` so legacy DLLs
//!   and permissive `levers.cfg` GUI writers never strip or break Hero directives.
//! - Missing `heroes.cfg` cleanly resolves to [`HeroMode::Off`]; invalid `heroes.cfg`
//!   disables Hero Mode only and never degrades `levers.cfg`.
//! - Hard safety ceilings:
//!   - `raw_flair_floor <= 100` (prevents `hook.rs` self-disable latch and `27.2.0` clamp drift).
//!   - `flair_rolled_max <= 105` (strictly `< 120` to avoid negative `40 - Flair_rolled / 3`
//!     at `0x184778350:L3106-3110` plus `0x18003dd80:L1495-1515` `+1` training bonus).
//!   - Never modifies out-of-range `CurlCapacity > 50` or `JumpingReach_eff > 20`.
//!   - Only verified match-safe PPM bits (`PMoo`, `PMok`, `PMpo`, `PMtt`, `PMBM`, opt-in `PMro`).

use std::collections::BTreeMap;

use crate::Lang;

/// File name of the standalone Hero Mode config that sits next to `levers.cfg`.
pub const HEROES_CFG_FILE_NAME: &str = "heroes.cfg";

/// Hard safety ceiling for Hero `raw_Flair` (`MATCH_PLAYER + 0x4A9`).
pub const MAX_SAFE_HERO_RAW_FLAIR: u8 = 100;
/// Hard safety ceiling for Hero `Flair_rolled` (`MATCH_PLAYER + 0x1E68`), strictly `< 120`.
pub const MAX_SAFE_HERO_FLAIR_ROLLED: i32 = 105;
/// Hard safety ceiling for Hero `Dribbling_rolled` floor (`MATCH_PLAYER + 0x1E74`).
/// Vanilla `Dribbling_rolled` reaches `0..=51`; `25` clears `(salt % 25) < Drib`, `30` clears `(salt % 30) < Drib`.
pub const MAX_SAFE_HERO_DRIB_FLOOR: i32 = 30;
/// Hard safety ceiling for Hero `FirstTouch_rolled` floor (`MATCH_PLAYER + 0x1E78`).
pub const MAX_SAFE_HERO_FT_FLOOR: i32 = 12;
/// Maximum number of explicit Hero UIDs allowed in one `heroes.cfg`.
pub const MAX_HERO_PLAYERS: usize = 64;
/// Recommended soft cap before warning about match pacing / star distinctiveness.
pub const RECOMMENDED_HERO_PLAYERS: usize = 5;

/// Verified 64-bit PPM bitmask constants (`playing_data + 0xE88` / `MATCH_PLAYER + 0x1168`).
pub const HERO_PPM_PMOO: u64 = 1u64 << 14; // Uses Outside Of Foot (Trivela)
pub const HERO_PPM_PMOK: u64 = 1u64 << 23; // Attempts Overhead Kicks
pub const HERO_PPM_PMPO: u64 = 1u64 << 27; // Knocks Ball Past Opponent
pub const HERO_PPM_PMTT: u64 = 1u64 << 35; // Tries Tricks
pub const HERO_PPM_PMBM: u64 = 1u64 << 46; // Likes To Beat Opponent Repeatedly
pub const HERO_PPM_PMRO: u64 = 1u64 << 51; // Runs With Ball Often (OPT-IN; natural attacker gate)

pub const ALLOWED_HERO_PPM_MASK: u64 =
    HERO_PPM_PMOO | HERO_PPM_PMOK | HERO_PPM_PMPO | HERO_PPM_PMTT | HERO_PPM_PMBM | HERO_PPM_PMRO;

/// Zone awakening trigger bitflags (active only on-pitch; crowd requires on-ball gate).
pub const HERO_ZONE_TRAILING: u8 = 1 << 0;
pub const HERO_ZONE_CLUTCH75: u8 = 1 << 1;
pub const HERO_ZONE_CROWD_1VN: u8 = 1 << 2;
pub const ALLOWED_HERO_ZONE_MASK: u8 =
    HERO_ZONE_TRAILING | HERO_ZONE_CLUTCH75 | HERO_ZONE_CROWD_1VN;

/// Global Hero Mode runtime switch in `heroes.cfg`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeroMode {
    /// Disabled: zero runtime writes; any previously boosted heroes are restored.
    #[default]
    Off,
    /// Read-only telemetry mode: logs matched UID / CA / status / on-ball ticks without writing.
    Observe,
    /// Active Hero Mode: matched UIDs bypass ability gates and take precedence over star tiers.
    On,
}

impl HeroMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Observe => "observe",
            Self::On => "on",
        }
    }

    pub fn parse_token(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "disabled" | "none" => Some(Self::Off),
            "observe" | "dry_run" | "dry-run" | "log" => Some(Self::Observe),
            "on" | "enabled" | "active" => Some(Self::On),
            _ => None,
        }
    }

    #[inline]
    pub fn is_active(self) -> bool {
        !matches!(self, Self::Off)
    }
}

/// Built-in Hero intensity tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeroPresetKind {
    /// Conservative showtime: zero 1v1 contest inflation (`drib=6`), `Flair_rolled [64..80]`.
    Steady,
    /// Recommended default: clearly exceeds Superstar T3 (`Flair_rolled [85..100]`, `drib=25`), no salt lock.
    #[default]
    Showman,
    /// Maximum showtime: `Flair_rolled [95..105]`, opt-in on-ball `+0..+2` Mod-3 salt lock + Zone awakening.
    Overload,
}

impl HeroPresetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Steady => "steady",
            Self::Showman => "showman",
            Self::Overload => "overload",
        }
    }

    pub fn parse_token(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "steady" | "clean" | "safe" => Some(Self::Steady),
            "showman" | "star" | "default" => Some(Self::Showman),
            "overload" | "god" | "max" | "showtime" => Some(Self::Overload),
            _ => None,
        }
    }
}

/// Optional playstyle archetype that chooses a curated safe PPM bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeroArchetype {
    /// Use the preset's own `ppm_mask`.
    #[default]
    Default,
    /// Brazilian flair dribbler: `PMtt | PMoo | PMpo`.
    Samba,
    /// Street 1vN skillster: `PMtt | PMBM | PMpo`.
    Street,
    /// Acrobatic showman: `PMtt | PMok | PMoo`.
    Acrobat,
}

impl HeroArchetype {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Samba => "samba",
            Self::Street => "street",
            Self::Acrobat => "acrobat",
        }
    }

    pub fn parse_token(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "default" | "preset" | "none" => Some(Self::Default),
            "samba" => Some(Self::Samba),
            "street" => Some(Self::Street),
            "acrobat" => Some(Self::Acrobat),
            _ => None,
        }
    }

    pub fn ppm_override(self) -> Option<u64> {
        match self {
            Self::Default => None,
            Self::Samba => Some(HERO_PPM_PMTT | HERO_PPM_PMOO | HERO_PPM_PMPO),
            Self::Street => Some(HERO_PPM_PMTT | HERO_PPM_PMBM | HERO_PPM_PMPO),
            Self::Acrobat => Some(HERO_PPM_PMTT | HERO_PPM_PMOK | HERO_PPM_PMOO),
        }
    }
}

/// Strategy for handling `MATCH_PLAYER + 0x1EC8` (`salt`) during `FLAIR -> RARE` `(tick + salt) % 3 == 0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeroSaltLockMode {
    /// Never touch `+0x1EC8` (vanilla 33.3% RARE rate once `raw_Flair >= 98`).
    #[default]
    Off,
    /// Minimal-perturbation `+0..=+2` Mod-3 lock strictly while player is on the ball
    /// (`*(usize*)(p + 0x2148) == p as usize`); immediately restored to vanilla `salt_v` off-ball.
    OnBallMod3,
}

impl HeroSaltLockMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::OnBallMod3 => "on_ball_mod3",
        }
    }

    pub fn parse_token(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "0" | "false" => Some(Self::Off),
            "on_ball_mod3" | "mod3" | "onball" | "on_ball" | "1" | "true" => {
                Some(Self::OnBallMod3)
            }
            _ => None,
        }
    }
}

/// Parameters defining one Hero preset tier (`steady`, `showman`, or `overload`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeroPresetSpec {
    /// Floor for `MATCH_PLAYER + 0x4A9` (`raw_Flair`, `0..=100`; `98` unlocks `denom=3`).
    pub raw_flair_floor: u8,
    /// Lower bound of target `Flair_rolled (+0x1E68)` band (`0..=flair_rolled_max`).
    pub flair_rolled_min: i32,
    /// Upper bound of target `Flair_rolled (+0x1E68)` band (`<= 105`).
    pub flair_rolled_max: i32,
    /// Floor for `Dribbling_rolled (+0x1E74)` (`0..=30`; `6` = exact entry gate, `16+` = elite).
    pub drib_rolled_floor: i32,
    /// Floor for `FirstTouch_rolled (+0x1E78)` (`0..=12`; `6` = exact `0x26` trap-skill gate).
    pub ft_rolled_floor: i32,
    /// Optional on-ball Mod-3 `salt` lock policy.
    pub salt_lock: HeroSaltLockMode,
    /// Target `FLAIR -> RARE` conditional probability in percent (`33..=100`) when `salt_lock == OnBallMod3`.
    pub rare_prob_pct: u8,
    /// Bitmask of enabled Zone awakening conditions (`HERO_ZONE_*`).
    pub zone_mask: u8,
    /// Allowed subset of `ALLOWED_HERO_PPM_MASK` applied during the match and restored on removal.
    pub ppm_mask: u64,
}

impl HeroPresetSpec {
    pub const DEFAULT_STEADY: Self = Self {
        raw_flair_floor: 98,
        flair_rolled_min: 64,
        flair_rolled_max: 80,
        drib_rolled_floor: 6,
        ft_rolled_floor: 6,
        salt_lock: HeroSaltLockMode::Off,
        rare_prob_pct: 33,
        zone_mask: 0,
        ppm_mask: 0,
    };

    pub const DEFAULT_SHOWMAN: Self = Self {
        raw_flair_floor: 98,
        flair_rolled_min: 85,
        flair_rolled_max: 100,
        drib_rolled_floor: 25,
        ft_rolled_floor: 6,
        salt_lock: HeroSaltLockMode::Off,
        rare_prob_pct: 33,
        zone_mask: 0,
        ppm_mask: HERO_PPM_PMTT,
    };

    pub const DEFAULT_OVERLOAD: Self = Self {
        raw_flair_floor: 98,
        flair_rolled_min: 95,
        flair_rolled_max: 105,
        drib_rolled_floor: 30,
        ft_rolled_floor: 6,
        salt_lock: HeroSaltLockMode::OnBallMod3,
        rare_prob_pct: 75,
        zone_mask: ALLOWED_HERO_ZONE_MASK,
        ppm_mask: HERO_PPM_PMTT | HERO_PPM_PMOO | HERO_PPM_PMOK | HERO_PPM_PMBM | HERO_PPM_PMPO,
    };

    /// Returns exact on-ball Mod-3 lock probability `p_lock = (3*r - 1) / 2` in `0.0..=1.0`
    /// so total `P(RARE | FLAIR) = p_lock * 1 + (1 - p_lock) * (1/3) = r`.
    pub fn salt_lock_probability(&self, zone_active: bool) -> f64 {
        if self.salt_lock != HeroSaltLockMode::OnBallMod3 {
            return 0.0;
        }
        let target_pct = if zone_active {
            self.rare_prob_pct
                .saturating_add(15)
                .min(95)
                .max(self.rare_prob_pct)
        } else {
            self.rare_prob_pct
        };
        let r = (target_pct as f64 / 100.0).clamp(1.0 / 3.0, 1.0);
        ((3.0 * r - 1.0) * 0.5).clamp(0.0, 1.0)
    }

    /// Returns effective `(flair_min, flair_max)` after optional Zone awakening uplift
    /// (still strictly clamped `<= MAX_SAFE_HERO_FLAIR_ROLLED = 105`).
    pub fn effective_flair_band(&self, zone_active: bool) -> (i32, i32) {
        if !zone_active {
            return (self.flair_rolled_min, self.flair_rolled_max);
        }
        let hi = (self.flair_rolled_max + 5).min(MAX_SAFE_HERO_FLAIR_ROLLED);
        let lo = (self.flair_rolled_min + 5).min(hi);
        (lo, hi)
    }

    pub fn format_directive(&self, kind: HeroPresetKind) -> String {
        format!(
            "hero_preset {} {} {} {} {} {} {} {} {} {}",
            kind.as_str(),
            self.raw_flair_floor,
            self.flair_rolled_min,
            self.flair_rolled_max,
            self.drib_rolled_floor,
            self.ft_rolled_floor,
            self.salt_lock.as_str(),
            self.rare_prob_pct,
            format_zone_tokens(self.zone_mask),
            format_hero_ppm_tokens(self.ppm_mask),
        )
    }
}

/// One designated player entry in `heroes.cfg`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroPlayerEntry {
    /// FM27 public database UID (`MATCH_PLAYER + 0x50`, `u32`, `!= 0 && != u32::MAX`).
    pub uid: u32,
    pub preset: HeroPresetKind,
    pub archetype: HeroArchetype,
    /// Opt-in flag allowing Hero Mode to apply to goalkeepers (`vanilla_attrs[0] >= 15`).
    pub allow_gk: bool,
    /// Opt-in `PMro` (`Runs With Ball Often`), applied at runtime only to natural attackers (`>= 15`).
    pub carry: bool,
    pub raw_flair_override: Option<u8>,
    pub flair_band_override: Option<(i32, i32)>,
    pub drib_floor_override: Option<i32>,
    pub ft_floor_override: Option<i32>,
    pub salt_lock_override: Option<HeroSaltLockMode>,
    pub rare_prob_override: Option<u8>,
    pub zone_mask_override: Option<u8>,
    pub ppm_override: Option<u64>,
    /// Optional human-readable inline `# comment` (e.g. player name).
    pub note: Option<String>,
}

impl HeroPlayerEntry {
    pub fn new(uid: u32, preset: HeroPresetKind) -> Self {
        Self {
            uid,
            preset,
            archetype: HeroArchetype::Default,
            allow_gk: false,
            carry: false,
            raw_flair_override: None,
            flair_band_override: None,
            drib_floor_override: None,
            ft_floor_override: None,
            salt_lock_override: None,
            rare_prob_override: None,
            zone_mask_override: None,
            ppm_override: None,
            note: None,
        }
    }

    pub fn format_directive(&self) -> String {
        let mut out = format!("hero_player {} {}", self.uid, self.preset.as_str());
        if self.archetype != HeroArchetype::Default {
            out.push_str(&format!(" archetype={}", self.archetype.as_str()));
        }
        if self.allow_gk {
            out.push_str(" gk=1");
        }
        if self.carry {
            out.push_str(" carry=1");
        }
        if let Some(rf) = self.raw_flair_override {
            out.push_str(&format!(" raw_flair={rf}"));
        }
        if let Some((lo, hi)) = self.flair_band_override {
            out.push_str(&format!(" flair={lo}..{hi}"));
        }
        if let Some(drib) = self.drib_floor_override {
            out.push_str(&format!(" drib={drib}"));
        }
        if let Some(ft) = self.ft_floor_override {
            out.push_str(&format!(" ft={ft}"));
        }
        if let Some(sl) = self.salt_lock_override {
            out.push_str(&format!(" salt={}", sl.as_str()));
        }
        if let Some(rp) = self.rare_prob_override {
            out.push_str(&format!(" rare={rp}"));
        }
        if let Some(zm) = self.zone_mask_override {
            out.push_str(&format!(" zone={}", format_zone_tokens(zm)));
        }
        if let Some(ppm) = self.ppm_override {
            out.push_str(&format!(" ppm={}", format_hero_ppm_tokens(ppm)));
        }
        if let Some(ref note) = self.note {
            let clean = sanitize_note(note);
            if !clean.is_empty() {
                out.push_str(&format!("   # {clean}"));
            }
        }
        out
    }
}

/// Makes a free-text note safe to write as a single-line inline `# comment`: every run of
/// control characters (line breaks, tabs, NUL, ...) becomes one space, then the ends are trimmed.
/// A raw line break would otherwise start a new `heroes.cfg` line and get the whole file rejected.
pub(crate) fn sanitize_note(note: &str) -> String {
    let mut out = String::with_capacity(note.len());
    let mut in_control_run = false;
    for c in note.chars() {
        if c.is_control() {
            if !in_control_run {
                out.push(' ');
            }
            in_control_run = true;
        } else {
            out.push(c);
            in_control_run = false;
        }
    }
    out.trim().to_string()
}

/// Fully resolved runtime specification for one designated Hero player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedHeroSpec {
    pub uid: u32,
    pub preset: HeroPresetKind,
    pub spec: HeroPresetSpec,
    pub allow_gk: bool,
    /// Whether `PMro` should be added when the player has a natural attacking position (`>= 15`).
    pub request_carry_pmro: bool,
}

/// Complete parsed `heroes.cfg` configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroConfig {
    pub mode: HeroMode,
    pub steady: HeroPresetSpec,
    pub showman: HeroPresetSpec,
    pub overload: HeroPresetSpec,
    pub players: Vec<HeroPlayerEntry>,
}

impl Default for HeroConfig {
    fn default() -> Self {
        Self {
            mode: HeroMode::Off,
            steady: HeroPresetSpec::DEFAULT_STEADY,
            showman: HeroPresetSpec::DEFAULT_SHOWMAN,
            overload: HeroPresetSpec::DEFAULT_OVERLOAD,
            players: Vec::new(),
        }
    }
}

/// Strict parse error with 1-based line number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroParseError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for HeroParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "heroes.cfg line {}: {}", self.line, self.message)
    }
}

#[derive(Debug, Clone, Default)]
pub struct HeroValidationReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl HeroValidationReport {
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }
}

impl HeroConfig {
    #[inline]
    pub fn is_runtime_active(&self) -> bool {
        self.mode.is_active() && !self.players.is_empty()
    }

    pub fn preset_spec(&self, kind: HeroPresetKind) -> HeroPresetSpec {
        match kind {
            HeroPresetKind::Steady => self.steady,
            HeroPresetKind::Showman => self.showman,
            HeroPresetKind::Overload => self.overload,
        }
    }

    pub fn preset_spec_mut(&mut self, kind: HeroPresetKind) -> &mut HeroPresetSpec {
        match kind {
            HeroPresetKind::Steady => &mut self.steady,
            HeroPresetKind::Showman => &mut self.showman,
            HeroPresetKind::Overload => &mut self.overload,
        }
    }

    pub fn find_player(&self, uid: u32) -> Option<&HeroPlayerEntry> {
        if uid == 0 || uid == u32::MAX {
            return None;
        }
        self.players.iter().find(|p| p.uid == uid)
    }

    pub fn resolve_player(&self, uid: u32) -> Option<ResolvedHeroSpec> {
        self.resolve_player_with_preset(uid, None)
    }

    /// Resolves `uid` with an optional preset override while preserving all per-player
    /// overrides (matching [`crate::HeroFileOp::SetPreset`] persistence semantics).
    pub fn resolve_player_with_preset(
        &self,
        uid: u32,
        preset_override: Option<HeroPresetKind>,
    ) -> Option<ResolvedHeroSpec> {
        let entry = self.find_player(uid)?;
        let preset = preset_override.unwrap_or(entry.preset);
        let mut spec = self.preset_spec(preset);
        if let Some(arch_ppm) = entry.archetype.ppm_override() {
            spec.ppm_mask = arch_ppm;
        }
        if let Some(rf) = entry.raw_flair_override {
            spec.raw_flair_floor = rf;
        }
        if let Some((lo, hi)) = entry.flair_band_override {
            spec.flair_rolled_min = lo;
            spec.flair_rolled_max = hi;
        }
        if let Some(drib) = entry.drib_floor_override {
            spec.drib_rolled_floor = drib;
        }
        if let Some(ft) = entry.ft_floor_override {
            spec.ft_rolled_floor = ft;
        }
        if let Some(sl) = entry.salt_lock_override {
            spec.salt_lock = sl;
        }
        if let Some(rp) = entry.rare_prob_override {
            spec.rare_prob_pct = rp;
        }
        if let Some(zm) = entry.zone_mask_override {
            spec.zone_mask = zm;
        }
        if let Some(ppm) = entry.ppm_override {
            spec.ppm_mask = ppm;
        }
        // Keep base PPMs separate from attacker-gated `PMro` unless explicitly requested via `ppm=...`
        let request_carry_pmro = entry.carry || (spec.ppm_mask & HERO_PPM_PMRO) != 0;
        spec.ppm_mask &= ALLOWED_HERO_PPM_MASK & !HERO_PPM_PMRO;

        Some(ResolvedHeroSpec {
            uid: entry.uid,
            preset,
            spec,
            allow_gk: entry.allow_gk,
            request_carry_pmro,
        })
    }

    /// Strict parser used by the native hook hot-reloader and export cross-checkers (English diagnostics).
    /// Rejects unknown directives, duplicate UIDs (citing both line numbers), sentinel UIDs,
    /// and any unsafe out-of-range values.
    pub fn parse_strict(text: &str) -> Result<Self, Vec<HeroParseError>> {
        Self::parse_strict_lang(text, Lang::En)
    }

    /// [`Self::parse_strict`] with every [`HeroParseError::message`] localized to `lang`.
    /// All languages accept and reject exactly the same input; only the message text differs.
    pub fn parse_strict_lang(text: &str, lang: Lang) -> Result<Self, Vec<HeroParseError>> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut cfg = Self::default();
        let mut errors: Vec<HeroParseError> = Vec::new();
        let mut seen_uids: BTreeMap<u32, usize> = BTreeMap::new();

        for (idx, raw_line) in text.lines().enumerate() {
            let line_no = idx + 1;
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let (code_part, note_part) = match trimmed.split_once('#') {
                Some((c, n)) => (c.trim(), Some(n.trim().to_string())),
                None => (trimmed, None),
            };
            if code_part.is_empty() {
                continue;
            }
            let parts: Vec<&str> = code_part.split_whitespace().collect();
            match parts[0] {
                "hero_mode" => {
                    if parts.len() != 2 {
                        errors.push(HeroParseError {
                            line: line_no,
                            message: msg_expected_syntax(lang, HERO_MODE_SYNTAX),
                        });
                        continue;
                    }
                    match HeroMode::parse_token(parts[1]) {
                        Some(mode) => cfg.mode = mode,
                        None => errors.push(HeroParseError {
                            line: line_no,
                            message: msg_invalid_choice(
                                lang,
                                "hero_mode",
                                parts[1],
                                &["off", "observe", "on"],
                            ),
                        }),
                    }
                }
                "hero_preset" => match parse_hero_preset_directive(&parts, lang) {
                    Ok((kind, spec)) => {
                        *cfg.preset_spec_mut(kind) = spec;
                    }
                    Err(msg) => errors.push(HeroParseError {
                        line: line_no,
                        message: msg,
                    }),
                },
                "hero_player" => match parse_hero_player_directive(&parts, note_part, lang) {
                    Ok(entry) => {
                        if let Some(&prev_line) = seen_uids.get(&entry.uid) {
                            let uid = entry.uid;
                            let pid = crate::vocab::player_id_label(lang);
                            errors.push(HeroParseError {
                                line: line_no,
                                message: match lang {
                                    Lang::ZhTw => format!(
                                        "英雄名單中的{pid} {uid} 重複（首次出現在第 {prev_line} 行，第 {line_no} 行再次出現）"
                                    ),
                                    Lang::ZhCn => format!(
                                        "英雄名单中的{pid} {uid} 重复（首次出现在第 {prev_line} 行，第 {line_no} 行再次出现）"
                                    ),
                                    Lang::En => format!(
                                        "duplicate hero {pid} {uid} (first defined on line {prev_line}, duplicated on line {line_no})"
                                    ),
                                    Lang::Ko => format!(
                                        "히어로 명단의 {pid} {uid} 중복 ({prev_line}번째 줄에서 처음 정의, {line_no}번째 줄에서 중복)"
                                    ),
                                    Lang::Ja => format!(
                                        "ヒーロー名簿で{pid} {uid} が重複しています（{prev_line}行目で定義済み、{line_no}行目で重複）"
                                    ),
                                },
                            });
                        } else {
                            seen_uids.insert(entry.uid, line_no);
                            cfg.players.push(entry);
                        }
                    }
                    Err(msg) => errors.push(HeroParseError {
                        line: line_no,
                        message: msg,
                    }),
                },
                other => errors.push(HeroParseError {
                    line: line_no,
                    message: match lang {
                        Lang::ZhTw => format!(
                            "無法辨識的指令「{other}」（只接受 hero_mode、hero_preset 或 hero_player）"
                        ),
                        Lang::ZhCn => format!(
                            "无法识别的指令“{other}”（只接受 hero_mode、hero_preset 或 hero_player）"
                        ),
                        Lang::En => format!(
                            "unknown directive \"{other}\" (expected hero_mode, hero_preset, or hero_player)"
                        ),
                        Lang::Ko => format!(
                            "알 수 없는 명령어 \"{other}\" (hero_mode, hero_preset, hero_player만 허용)"
                        ),
                        Lang::Ja => format!(
                            "不明な命令「{other}」（hero_mode / hero_preset / hero_player のみ有効）"
                        ),
                    },
                }),
            }
        }

        if cfg.players.len() > MAX_HERO_PLAYERS {
            let count = cfg.players.len();
            errors.push(HeroParseError {
                line: text.lines().count().max(1),
                message: match lang {
                    Lang::ZhTw => format!("英雄名單人數 {count} 超過上限 {MAX_HERO_PLAYERS}"),
                    Lang::ZhCn => format!("英雄名单人数 {count} 超过上限 {MAX_HERO_PLAYERS}"),
                    Lang::En => {
                        format!("hero list has {count} players, exceeding the maximum of {MAX_HERO_PLAYERS}")
                    }
                    Lang::Ko => format!(
                        "히어로 명단 인원 {count}명이 상한 {MAX_HERO_PLAYERS}명을 초과했습니다"
                    ),
                    Lang::Ja => {
                        format!("ヒーロー名簿の登録数（{count}人）が上限の {MAX_HERO_PLAYERS} 人を超えています")
                    }
                },
            });
        }

        if errors.is_empty() {
            Ok(cfg)
        } else {
            Err(errors)
        }
    }

    pub fn validate(&self) -> HeroValidationReport {
        self.validate_lang(Lang::En)
    }

    pub fn validate_lang(&self, lang: Lang) -> HeroValidationReport {
        let mut rep = HeroValidationReport::default();

        for (kind, spec) in [
            (HeroPresetKind::Steady, self.steady),
            (HeroPresetKind::Showman, self.showman),
            (HeroPresetKind::Overload, self.overload),
        ] {
            let head = hero_preset_head(kind, lang);
            validate_spec(&head, spec, lang, &mut rep);
        }

        if self.players.len() > MAX_HERO_PLAYERS {
            rep.errors.push(match lang {
                Lang::ZhTw => format!(
                    "英雄名單人數 {} 超過上限 {MAX_HERO_PLAYERS}",
                    self.players.len()
                ),
                Lang::ZhCn => format!(
                    "英雄名单人数 {} 超过上限 {MAX_HERO_PLAYERS}",
                    self.players.len()
                ),
                Lang::En => format!(
                    "Hero list size ({}) exceeds the limit of {MAX_HERO_PLAYERS}.",
                    self.players.len()
                ),
                Lang::Ko => format!(
                    "히어로 명단 인원 {}명이 상한 {MAX_HERO_PLAYERS}명을 초과했습니다",
                    self.players.len()
                ),
                Lang::Ja => format!(
                    "ヒーロー名簿の登録数（{}人）が上限の {MAX_HERO_PLAYERS} 人を超えています",
                    self.players.len()
                ),
            });
        } else if self.mode.is_active() && self.players.len() > RECOMMENDED_HERO_PLAYERS {
            rep.warnings.push(match lang {
                Lang::ZhTw => format!(
                    "目前指定了 {} 位英雄（建議控制在 {RECOMMENDED_HERO_PLAYERS} 位以內，避免破壞比賽節奏）",
                    self.players.len()
                ),
                Lang::ZhCn => format!(
                    "当前指定了 {} 位英雄（建议控制在 {RECOMMENDED_HERO_PLAYERS} 位以内，避免破坏比赛节奏）",
                    self.players.len()
                ),
                Lang::En => format!(
                    "{} players on the hero list ({RECOMMENDED_HERO_PLAYERS} or fewer recommended for match pacing).",
                    self.players.len()
                ),
                Lang::Ko => format!(
                    "히어로가 {}명 지정되어 있습니다 (경기 흐름을 위해 {RECOMMENDED_HERO_PLAYERS}명 이하 권장)",
                    self.players.len()
                ),
                Lang::Ja => format!(
                    "ヒーローが {} 人指定されています（試合のテンポを保つため {RECOMMENDED_HERO_PLAYERS} 人以下を推奨）",
                    self.players.len()
                ),
            });
        }

        let mut seen = BTreeMap::<u32, usize>::new();
        let pid = crate::vocab::player_id_label(lang);
        for (idx, p) in self.players.iter().enumerate() {
            let entry_no = idx + 1;
            if p.uid == 0 || p.uid == u32::MAX {
                rep.errors.push(match lang {
                    Lang::ZhTw => format!(
                        "英雄名單第 {entry_no} 筆使用了系統保留的{pid} {}，無法使用",
                        p.uid
                    ),
                    Lang::ZhCn => format!(
                        "英雄名单第 {entry_no} 条使用了系统保留的{pid} {}，无法使用",
                        p.uid
                    ),
                    Lang::En => format!(
                        "Hero list entry #{entry_no} uses reserved {pid} {} (not allowed).",
                        p.uid
                    ),
                    Lang::Ko => format!(
                        "히어로 명단 {entry_no}번째 항목의 {pid} {} 값은 예약된 값이라 사용할 수 없습니다",
                        p.uid
                    ),
                    Lang::Ja => format!(
                        "ヒーロー名簿 {entry_no} 件目の{pid} {} は予約値のため使用できません",
                        p.uid
                    ),
                });
            } else if let Some(prev) = seen.insert(p.uid, entry_no) {
                rep.errors.push(match lang {
                    Lang::ZhTw => format!(
                        "英雄名單中的{pid} {} 重複（第 {prev} 筆與第 {entry_no} 筆）",
                        p.uid
                    ),
                    Lang::ZhCn => format!(
                        "英雄名单中的{pid} {} 重复（第 {prev} 条与第 {entry_no} 条）",
                        p.uid
                    ),
                    Lang::En => format!(
                        "Duplicate hero {pid} {} (entries #{prev} and #{entry_no}).",
                        p.uid
                    ),
                    Lang::Ko => format!(
                        "히어로 명단의 {pid} {} 중복 (항목 #{prev} 및 #{entry_no})",
                        p.uid
                    ),
                    Lang::Ja => format!(
                        "ヒーロー名簿で{pid} {} が重複しています（{prev}件目と{entry_no}件目）",
                        p.uid
                    ),
                });
            }
            if let Some(resolved) = self.resolve_player(p.uid) {
                let head = hero_player_head(pid, p.uid, lang);
                validate_spec(&head, resolved.spec, lang, &mut rep);
                if self.mode == HeroMode::On && resolved.request_carry_pmro {
                    let carry = crate::vocab::player_trait_name(
                        crate::vocab::PlayerTrait::RunsWithBallOften,
                        lang,
                    );
                    rep.warnings.push(match lang {
                        Lang::ZhTw => format!(
                            "{pid} {} 開啟了「{carry}」，比賽中只對前場進攻位置（評分 ≥ 15）生效",
                            p.uid
                        ),
                        Lang::ZhCn => format!(
                            "{pid} {} 开启了“{carry}”，比赛中只对前场进攻位置（评分 ≥ 15）生效",
                            p.uid
                        ),
                        Lang::En => format!(
                            "{pid} {} has \"{carry}\" enabled; in a match it applies only to attacking positions (rating 15+).",
                            p.uid
                        ),
                        Lang::Ko => format!(
                            "{pid} {}에 '{carry}' 특성이 켜져 있습니다. 경기 중에는 공격 포지션(숙련도 15 이상)에만 적용됩니다",
                            p.uid
                        ),
                        Lang::Ja => format!(
                            "{pid} {} は「{carry}」が有効です。試合中は攻撃的ポジション（適性15以上）にのみ適用されます",
                            p.uid
                        ),
                    });
                }
            }
        }

        rep
    }

    /// Serializes into canonical `heroes.cfg` text guaranteed to round-trip through [`Self::parse_strict`].
    pub fn serialize(&self) -> String {
        let mut out = String::new();
        out.push_str("# FM27 Engine Tuner — Hero Mode (requires fm27_engine_hook.dll >= 2.3.0)\n");
        out.push_str("# Place this file next to levers.cfg (missing file = Hero Mode off).\n");
        out.push_str("# Mode: off | observe (log-only telemetry) | on (active, overrides Star Tiers for matched UIDs)\n");
        out.push_str("# Presets: steady (drib=6 zero-inflation) | showman (default, beats T3) | overload (+0..+2 on-ball Mod-3 + Zone)\n\n");

        out.push_str(&format!("hero_mode {}\n", self.mode.as_str()));

        let mut emitted_preset = false;
        if self.steady != HeroPresetSpec::DEFAULT_STEADY {
            out.push_str(&self.steady.format_directive(HeroPresetKind::Steady));
            out.push('\n');
            emitted_preset = true;
        }
        if self.showman != HeroPresetSpec::DEFAULT_SHOWMAN {
            out.push_str(&self.showman.format_directive(HeroPresetKind::Showman));
            out.push('\n');
            emitted_preset = true;
        }
        if self.overload != HeroPresetSpec::DEFAULT_OVERLOAD {
            out.push_str(&self.overload.format_directive(HeroPresetKind::Overload));
            out.push('\n');
            emitted_preset = true;
        }
        if emitted_preset {
            out.push('\n');
        }

        if self.players.is_empty() {
            out.push_str("# Example:\n");
            out.push_str("# hero_player 2000123456 showman archetype=samba   # Your Wonderkid\n");
        } else {
            for p in &self.players {
                out.push_str(&p.format_directive());
                out.push('\n');
            }
        }
        out
    }
}

fn hero_preset_head(kind: HeroPresetKind, lang: Lang) -> String {
    let preset = crate::vocab::hero_preset_name(kind, lang);
    match lang {
        Lang::ZhTw => format!("英雄預設組「{preset}」："),
        Lang::ZhCn => format!("英雄预设组“{preset}”："),
        Lang::En => format!("{preset} preset: "),
        Lang::Ko => format!("히어로 프리셋({preset}): "),
        Lang::Ja => format!("ヒーロープリセット「{preset}」："),
    }
}

fn hero_player_head(pid: &str, uid: u32, lang: Lang) -> String {
    match lang {
        Lang::ZhTw | Lang::ZhCn | Lang::Ja => format!("{pid} {uid}："),
        Lang::En | Lang::Ko => format!("{pid} {uid}: "),
    }
}

fn hero_floor_field_name(kind: u8, lang: Lang) -> &'static str {
    match (kind, lang) {
        (0, Lang::ZhTw) => "盤帶臨場下限",
        (0, Lang::ZhCn) => "盘带临场下限",
        (0, Lang::En) => "Live Dribbling Floor",
        (0, Lang::Ko) => "경기 중 드리블 하한",
        (0, Lang::Ja) => "試合中ドリブル下限",
        (1, Lang::ZhTw) => "停球臨場下限",
        (1, Lang::ZhCn) => "停球临场下限",
        (1, Lang::En) => "Live First Touch Floor",
        (1, Lang::Ko) => "경기 중 퍼스트 터치 하한",
        (1, Lang::Ja) => "試合中ファーストタッチ下限",
        (_, lang) => crate::vocab::mechanic_name(crate::vocab::Mechanic::RareRate, lang),
    }
}

fn validate_spec(head: &str, spec: HeroPresetSpec, lang: Lang, rep: &mut HeroValidationReport) {
    let floor = crate::vocab::mechanic_name(crate::vocab::Mechanic::BaseFlairFloor, lang);
    let live_flair = crate::vocab::mechanic_name(crate::vocab::Mechanic::LiveFlair, lang);
    let boost = crate::vocab::mechanic_name(crate::vocab::Mechanic::RareBoost, lang);
    let rate = crate::vocab::mechanic_name(crate::vocab::Mechanic::RareRate, lang);
    let clutch = crate::vocab::mechanic_name(crate::vocab::Mechanic::ClutchBoost, lang);
    let flair = crate::vocab::game_term(crate::vocab::GameTerm::Flair, lang);
    let traits = crate::vocab::game_term(crate::vocab::GameTerm::PlayerTraits, lang);
    if spec.raw_flair_floor > MAX_SAFE_HERO_RAW_FLAIR {
        let v = spec.raw_flair_floor;
        rep.errors.push(match lang {
            Lang::ZhTw => format!("{head}{floor}為 {v}，超過安全上限 {MAX_SAFE_HERO_RAW_FLAIR}"),
            Lang::ZhCn => format!("{head}{floor}为 {v}，超过安全上限 {MAX_SAFE_HERO_RAW_FLAIR}"),
            Lang::En => format!("{head}{floor} ({v}) exceeds the maximum of {MAX_SAFE_HERO_RAW_FLAIR}."),
            Lang::Ko => format!("{head}{floor}({v}) 값이 상한({MAX_SAFE_HERO_RAW_FLAIR})을 초과했습니다"),
            Lang::Ja => format!("{head}{floor}（{v}）が上限 {MAX_SAFE_HERO_RAW_FLAIR} を超えています"),
        });
    }
    if spec.flair_rolled_min < 0
        || spec.flair_rolled_max > MAX_SAFE_HERO_FLAIR_ROLLED
        || spec.flair_rolled_min > spec.flair_rolled_max
    {
        let (lo, hi) = (spec.flair_rolled_min, spec.flair_rolled_max);
        rep.errors.push(match lang {
            Lang::ZhTw => format!("{head}才華臨場區間（{lo}–{hi}）超出安全範圍（0–{MAX_SAFE_HERO_FLAIR_ROLLED}，且下限不可高於上限）"),
            Lang::ZhCn => format!("{head}才华临场区间（{lo}–{hi}）超出安全范围（0–{MAX_SAFE_HERO_FLAIR_ROLLED}，且下限不能高于上限）"),
            Lang::En => format!("{head}{live_flair} band ({lo}–{hi}) is outside the safe range (0–{MAX_SAFE_HERO_FLAIR_ROLLED}, and minimum cannot exceed maximum)."),
            Lang::Ko => format!("{head}{live_flair} 구간({lo}–{hi}) 값이 안전 범위(0–{MAX_SAFE_HERO_FLAIR_ROLLED}, 하한이 상한을 넘을 수 없음)를 벗어났습니다"),
            Lang::Ja => format!("{head}{live_flair}の範囲（{lo}～{hi}）が安全範囲（0～{MAX_SAFE_HERO_FLAIR_ROLLED}、下限は上限以下）外です"),
        });
    }
    let out_of_range = |kind: u8, value: i32, lo: i32, hi: i32| {
        let field = hero_floor_field_name(kind, lang);
        match lang {
            Lang::ZhTw => format!("{head}{field}為 {value}，超出有效範圍（{lo}–{hi}）"),
            Lang::ZhCn => format!("{head}{field}为 {value}，超出有效范围（{lo}–{hi}）"),
            Lang::En => format!("{head}{field} ({value}) is out of range ({lo}–{hi})."),
            Lang::Ko => format!("{head}{field}({value}) 값이 허용 범위({lo}–{hi})를 벗어났습니다"),
            Lang::Ja => format!("{head}{field}（{value}）が有効範囲（{lo}～{hi}）外です"),
        }
    };
    if !(0..=MAX_SAFE_HERO_DRIB_FLOOR).contains(&spec.drib_rolled_floor) {
        rep.errors.push(out_of_range(0, spec.drib_rolled_floor, 0, MAX_SAFE_HERO_DRIB_FLOOR));
    }
    if !(0..=MAX_SAFE_HERO_FT_FLOOR).contains(&spec.ft_rolled_floor) {
        rep.errors.push(out_of_range(1, spec.ft_rolled_floor, 0, MAX_SAFE_HERO_FT_FLOOR));
    }
    if !(33..=100).contains(&spec.rare_prob_pct) {
        rep.errors.push(out_of_range(2, i32::from(spec.rare_prob_pct), 33, 100));
    }
    if spec.salt_lock == HeroSaltLockMode::OnBallMod3 && spec.raw_flair_floor < 98 {
        let v = spec.raw_flair_floor;
        rep.warnings.push(match lang {
            Lang::ZhTw => format!("{head}已開啟「{boost}」，但{floor}為 {v}（低於 98）；FM27 僅在{flair}達 98 以上時才能解鎖原版最高{rate}（33%），否則無法達到目標{rate}"),
            Lang::ZhCn => format!("{head}已开启“{boost}”，但{floor}为 {v}（低于 98）；FM27 仅在{flair}达到 98 及以上时才解锁原版最高{rate}（33%），低于 98 将无法达到设定的{rate}"),
            Lang::En => format!("{head}{boost} is enabled with {floor} set to {v} (below 98). FM27 requires {flair} 98 or higher for the top vanilla {rate} (33%), so lower values cannot reach the target {rate}."),
            Lang::Ko => format!("{head}{boost}가 켜져 있지만 {floor}이 {v}(98 미만)입니다. FM27에서는 {flair}이 98 이상일 때만 기본 최고 {rate}(33%)에 도달하므로, 그보다 낮으면 목표 {rate}에 도달할 수 없습니다"),
            Lang::Ja => format!("{head}{boost}が有効ですが、{floor}が {v}（98未満）です。FM27 では{flair}が98以上のときのみ通常の{rate}の上限（33%）が解放されるため、98未満では目標の{rate}に届きません"),
        });
    }
    if (spec.zone_mask & !ALLOWED_HERO_ZONE_MASK) != 0 {
        rep.errors.push(match lang {
            Lang::ZhTw => format!("{head}含有不支援的{clutch}設定"),
            Lang::ZhCn => format!("{head}包含不支持的{clutch}触发条件"),
            Lang::En => format!("{head}{clutch} contains unsupported trigger conditions."),
            Lang::Ko => format!("{head}{clutch} 설정에 지원되지 않는 항목이 포함되어 있습니다"),
            Lang::Ja => format!("{head}{clutch}の設定に未対応の項目が含まれています"),
        });
    }
    if (spec.ppm_mask & !ALLOWED_HERO_PPM_MASK) != 0 {
        rep.errors.push(match lang {
            Lang::ZhTw => format!("{head}含有不支援的{traits}設定"),
            Lang::ZhCn => format!("{head}包含不支持的{traits}设置"),
            Lang::En => format!("{head}{traits} contain unsupported entries."),
            Lang::Ko => format!("{head}{traits} 설정에 지원되지 않는 항목이 포함되어 있습니다"),
            Lang::Ja => format!("{head}{traits}の設定に未対応の項目が含まれています"),
        });
    }
}

pub fn format_zone_tokens(mask: u8) -> String {
    let mut parts = Vec::with_capacity(3);
    if (mask & HERO_ZONE_TRAILING) != 0 {
        parts.push("trailing");
    }
    if (mask & HERO_ZONE_CLUTCH75) != 0 {
        parts.push("clutch75");
    }
    if (mask & HERO_ZONE_CROWD_1VN) != 0 {
        parts.push("crowd_1vn");
    }
    if parts.is_empty() {
        "none".to_string()
    } else {
        parts.join(",")
    }
}

/// Parses a comma-separated Zone trigger list (`none`, `all`, or `trailing,clutch75,crowd_1vn`)
/// with English diagnostics.
pub fn parse_zone_tokens(raw: &str) -> Result<u8, String> {
    parse_zone_tokens_lang(raw, Lang::En)
}

fn parse_zone_tokens_lang(raw: &str, lang: Lang) -> Result<u8, String> {
    let t = raw.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("none") || t == "0" || t.eq_ignore_ascii_case("off") {
        return Ok(0);
    }
    if t.eq_ignore_ascii_case("all") {
        return Ok(ALLOWED_HERO_ZONE_MASK);
    }
    let mut mask = 0u8;
    for tok in t.split(',') {
        let s = tok.trim();
        if s.is_empty() {
            continue;
        }
        match s.to_ascii_lowercase().as_str() {
            "trailing" | "behind" => mask |= HERO_ZONE_TRAILING,
            "clutch75" | "clutch" | "late" => mask |= HERO_ZONE_CLUTCH75,
            "crowd_1vn" | "crowd" | "1vn" => mask |= HERO_ZONE_CROWD_1VN,
            other => {
                return Err(match lang {
                    Lang::ZhTw => format!(
                        "無法辨識的關鍵爆發條件（zone）「{other}」（可用：none、all、trailing、clutch75、crowd_1vn）"
                    ),
                    Lang::ZhCn => format!(
                        "无法识别的关键爆发条件（zone）“{other}”（可用：none、all、trailing、clutch75、crowd_1vn）"
                    ),
                    Lang::En => format!(
                        "unknown zone trigger \"{other}\" (allowed: none, all, trailing, clutch75, crowd_1vn)"
                    ),
                    Lang::Ko => format!(
                        "알 수 없는 zone 트리거 \"{other}\" (허용: none, all, trailing, clutch75, crowd_1vn)"
                    ),
                    Lang::Ja => format!(
                        "不明な zone トリガー「{other}」（指定可能：none / all / trailing / clutch75 / crowd_1vn）"
                    ),
                });
            }
        }
    }
    Ok(mask)
}

pub fn format_hero_ppm_tokens(mask: u64) -> String {
    let mut names = Vec::with_capacity(6);
    if (mask & HERO_PPM_PMTT) != 0 {
        names.push("PMtt");
    }
    if (mask & HERO_PPM_PMOO) != 0 {
        names.push("PMoo");
    }
    if (mask & HERO_PPM_PMOK) != 0 {
        names.push("PMok");
    }
    if (mask & HERO_PPM_PMBM) != 0 {
        names.push("PMBM");
    }
    if (mask & HERO_PPM_PMPO) != 0 {
        names.push("PMpo");
    }
    if (mask & HERO_PPM_PMRO) != 0 {
        names.push("PMro");
    }
    if names.is_empty() {
        "none".to_string()
    } else {
        names.join(",")
    }
}

/// Parses a comma-separated Hero PPM token list (`none` or `PMtt,PMoo,PMok,PMBM,PMpo,PMro`)
/// with English diagnostics.
pub fn parse_hero_ppm_tokens(raw: &str) -> Result<u64, String> {
    parse_hero_ppm_tokens_lang(raw, Lang::En)
}

fn parse_hero_ppm_tokens_lang(raw: &str, lang: Lang) -> Result<u64, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") || trimmed == "0" {
        return Ok(0);
    }
    let mut mask = 0u64;
    for tok in trimmed.split(',') {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        match t.to_ascii_lowercase().as_str() {
            "pmoo" => mask |= HERO_PPM_PMOO,
            "pmok" => mask |= HERO_PPM_PMOK,
            "pmpo" => mask |= HERO_PPM_PMPO,
            "pmtt" => mask |= HERO_PPM_PMTT,
            "pmbm" => mask |= HERO_PPM_PMBM,
            "pmro" => mask |= HERO_PPM_PMRO,
            other => {
                return Err(match lang {
                    Lang::ZhTw => format!(
                        "無法辨識的球員習慣設定「{other}」（可用：none、PMtt、PMoo、PMok、PMBM、PMpo、PMro）"
                    ),
                    Lang::ZhCn => format!(
                        "无法识别的球员习惯代码“{other}”（可用：none、PMtt、PMoo、PMok、PMBM、PMpo、PMro）"
                    ),
                    Lang::En => format!(
                        "unknown player trait \"{other}\" (allowed: none, PMtt, PMoo, PMok, PMBM, PMpo, PMro)"
                    ),
                    Lang::Ko => format!(
                        "알 수 없는 선수 특성 값 \"{other}\" (허용: none, PMtt, PMoo, PMok, PMBM, PMpo, PMro)"
                    ),
                    Lang::Ja => format!(
                        "不明な選手の特徴「{other}」（指定可能：none / PMtt / PMoo / PMok / PMBM / PMpo / PMro）"
                    ),
                });
            }
        }
    }
    Ok(mask)
}

// ---- Localized strict-parser diagnostics shared by several directives ----
// Field names, option keys, and tokens stay verbatim in every language because they are the
// literal `heroes.cfg` spellings the user has to type.

const HERO_MODE_SYNTAX: &str = "hero_mode <off|observe|on>";
const HERO_PRESET_SYNTAX: &str = "hero_preset <steady|showman|overload> <raw_flair> <flair_min> <flair_max> <drib_floor> <ft_floor> <off|on_ball_mod3> <rare_pct> <zone> <ppm>";
const HERO_PLAYER_SYNTAX: &str = "hero_player <uid> [steady|showman|overload] [key=val ...]";
const HERO_PRESET_CHOICES: &[&str] = &["steady", "showman", "overload"];
const HERO_SALT_LOCK_CHOICES: &[&str] = &["off", "on_ball_mod3"];

fn msg_expected_syntax(lang: Lang, syntax: &str) -> String {
    match lang {
        Lang::ZhTw => format!("格式應為 `{syntax}`"),
        Lang::ZhCn => format!("格式应为 `{syntax}`"),
        Lang::En => format!("expected `{syntax}`"),
        Lang::Ko => format!("`{syntax}` 형식이어야 합니다"),
        Lang::Ja => format!("`{syntax}` 形式で指定してください"),
    }
}

/// `invalid <field> "<raw>" (expected a, b, or c)` for a token that must be one of `choices`.
fn msg_invalid_choice(lang: Lang, field: &str, raw: &str, choices: &[&str]) -> String {
    // "a <or> b" for two choices, "a<sep>b<last_sep>c" for three or more.
    let join = |sep: &str, last_sep: &str, pair_sep: &str| match choices {
        [] => String::new(),
        [only] => (*only).to_string(),
        [a, b] => format!("{a}{pair_sep}{b}"),
        [head @ .., last] => format!("{}{last_sep}{last}", head.join(sep)),
    };
    match lang {
        Lang::ZhTw => format!("{field}「{raw}」無效（只接受 {}）", join("、", " 或 ", " 或 ")),
        Lang::ZhCn => format!("{field}“{raw}”无效（只接受 {}）", join("、", " 或 ", " 或 ")),
        Lang::En => format!(
            "invalid {field} \"{raw}\" (expected {})",
            join(", ", ", or ", " or ")
        ),
        Lang::Ko => format!(
            "잘못된 {field} \"{raw}\" ({} 중 하나여야 함)",
            join(", ", ", ", ", ")
        ),
        Lang::Ja => format!(
            "{field}「{raw}」は無効です（{} のいずれか）",
            join(" / ", " / ", " / ")
        ),
    }
}

/// `invalid <field> "<raw>"` for a `key=value` option whose value does not parse.
fn msg_invalid_value(lang: Lang, field: &str, raw: &str) -> String {
    match lang {
        Lang::ZhTw => format!("{field}「{raw}」無效"),
        Lang::ZhCn => format!("{field}“{raw}”无效"),
        Lang::En => format!("invalid {field} \"{raw}\""),
        Lang::Ko => format!("잘못된 {field} \"{raw}\""),
        Lang::Ja => format!("{field}「{raw}」は無効です"),
    }
}

fn msg_not_integer(lang: Lang, field: &str, raw: &str) -> String {
    match lang {
        Lang::ZhTw => format!("{field}「{raw}」不是整數"),
        Lang::ZhCn => format!("{field}“{raw}”不是整数"),
        Lang::En => format!("{field} \"{raw}\" is not an integer"),
        Lang::Ko => format!("{field} \"{raw}\" 값이 정수가 아닙니다"),
        Lang::Ja => format!("{field}「{raw}」が整数ではありません"),
    }
}

fn msg_not_u8(lang: Lang, field: &str, raw: &str, lo: u8, hi: u8) -> String {
    match lang {
        Lang::ZhTw => format!("{field}「{raw}」不是 {lo}–{hi} 的整數"),
        Lang::ZhCn => format!("{field}“{raw}”不是 {lo}–{hi} 之间的整数"),
        Lang::En => format!("{field} \"{raw}\" must be a whole number from {lo} to {hi}"),
        Lang::Ko => format!("{field} \"{raw}\" 값이 {lo}–{hi} 사이의 정수가 아닙니다"),
        Lang::Ja => format!("{field}「{raw}」は {lo}～{hi} の整数ではありません"),
    }
}

fn msg_out_of_range(lang: Lang, field: &str, value: i32, lo: i32, hi: i32) -> String {
    match lang {
        Lang::ZhTw => format!("{field} {value} 超出有效範圍（{lo}–{hi}）"),
        Lang::ZhCn => format!("{field} {value} 超出有效范围（{lo}–{hi}）"),
        Lang::En => format!("{field} {value} is out of range ({lo}–{hi})"),
        Lang::Ko => format!("{field} {value} 값이 허용 범위({lo}–{hi})를 벗어났습니다"),
        Lang::Ja => format!("{field} の値 {value} が有効範囲（{lo}～{hi}）外です"),
    }
}

fn msg_raw_flair_exceeds(lang: Lang, value: u8) -> String {
    match lang {
        Lang::ZhTw => format!("raw_flair {value} 超過上限 {MAX_SAFE_HERO_RAW_FLAIR}"),
        Lang::ZhCn => format!("raw_flair {value} 超过上限 {MAX_SAFE_HERO_RAW_FLAIR}"),
        Lang::En => format!("raw_flair {value} exceeds {MAX_SAFE_HERO_RAW_FLAIR}"),
        Lang::Ko => format!("raw_flair {value} 값이 상한({MAX_SAFE_HERO_RAW_FLAIR})을 초과했습니다"),
        Lang::Ja => format!("raw_flair {value} が上限 {MAX_SAFE_HERO_RAW_FLAIR} を超えています"),
    }
}

fn parse_bool_flag(raw: &str, key: &str, lang: Lang) -> Result<bool, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => Err(match lang {
            Lang::ZhTw => format!("{key}=「{other}」不是有效的開關值（只接受 0、1、true 或 false）"),
            Lang::ZhCn => format!("{key}=“{other}”不是有效的开关值（仅接受 0、1、true 或 false）"),
            Lang::En => format!("invalid value for {key}=\"{other}\" (expected 0|1|true|false)"),
            Lang::Ko => format!(
                "{key}=\"{other}\" 값이 올바르지 않습니다 (0|1|true|false 중 하나여야 합니다)"
            ),
            Lang::Ja => format!(
                "{key}=「{other}」は無効な値です（0 / 1 / true / false のいずれか）"
            ),
        }),
    }
}

fn parse_flair_band(raw: &str, lang: Lang) -> Result<(i32, i32), String> {
    let (a, b) = raw
        .split_once("..")
        .or_else(|| raw.split_once('-'))
        .ok_or_else(|| match lang {
            Lang::ZhTw => format!("才華臨場區間（flair）「{raw}」無效（格式應為 最小值..最大值，例如 85..100）"),
            Lang::ZhCn => format!("才华临场区间（flair）“{raw}”无效（格式应为 最小值..最大值，例如 85..100）"),
            Lang::En => format!("invalid flair band \"{raw}\" (expected <min>..<max>, e.g. 85..100)"),
            Lang::Ko => format!("잘못된 flair 구간 \"{raw}\" (<min>..<max> 형식, 예: 85..100)"),
            Lang::Ja => format!("flair 区間「{raw}」は無効です（<min>..<max> 形式で指定、例：85..100）"),
        })?;
    let lo = a
        .trim()
        .parse::<i32>()
        .map_err(|_| msg_invalid_value(lang, "flair min", a))?;
    let hi = b
        .trim()
        .parse::<i32>()
        .map_err(|_| msg_invalid_value(lang, "flair max", b))?;
    if lo < 0 || hi > MAX_SAFE_HERO_FLAIR_ROLLED || lo > hi {
        return Err(match lang {
            Lang::ZhTw => format!(
                "flair 區間 {lo}..{hi} 超出安全範圍（須滿足 0 <= min <= max <= {MAX_SAFE_HERO_FLAIR_ROLLED}）"
            ),
            Lang::ZhCn => format!(
                "flair 区间 {lo}..{hi} 超出安全范围（须满足 0 <= min <= max <= {MAX_SAFE_HERO_FLAIR_ROLLED}）"
            ),
            Lang::En => format!(
                "flair band {lo}..{hi} out of safe range (0 <= min <= max <= {MAX_SAFE_HERO_FLAIR_ROLLED})"
            ),
            Lang::Ko => format!(
                "flair 구간 {lo}..{hi} 값이 안전 범위(0 <= min <= max <= {MAX_SAFE_HERO_FLAIR_ROLLED})를 벗어났습니다"
            ),
            Lang::Ja => format!(
                "flair 区間 {lo}..{hi} が安全範囲（0 <= min <= max <= {MAX_SAFE_HERO_FLAIR_ROLLED}）外です"
            ),
        });
    }
    Ok((lo, hi))
}

fn parse_hero_preset_directive(
    parts: &[&str],
    lang: Lang,
) -> Result<(HeroPresetKind, HeroPresetSpec), String> {
    if parts.len() != 11 {
        return Err(msg_expected_syntax(lang, HERO_PRESET_SYNTAX));
    }
    let kind = HeroPresetKind::parse_token(parts[1])
        .ok_or_else(|| msg_invalid_choice(lang, "preset", parts[1], HERO_PRESET_CHOICES))?;
    let raw_flair_floor = parts[2]
        .parse::<u8>()
        .map_err(|_| msg_not_u8(lang, "raw_flair", parts[2], 0, MAX_SAFE_HERO_RAW_FLAIR))?;
    if raw_flair_floor > MAX_SAFE_HERO_RAW_FLAIR {
        return Err(msg_raw_flair_exceeds(lang, raw_flair_floor));
    }
    let flair_rolled_min = parts[3]
        .parse::<i32>()
        .map_err(|_| msg_not_integer(lang, "flair_min", parts[3]))?;
    let flair_rolled_max = parts[4]
        .parse::<i32>()
        .map_err(|_| msg_not_integer(lang, "flair_max", parts[4]))?;
    if flair_rolled_min < 0
        || flair_rolled_max > MAX_SAFE_HERO_FLAIR_ROLLED
        || flair_rolled_min > flair_rolled_max
    {
        return Err(match lang {
            Lang::ZhTw => format!(
                "才華臨場區間（flair）[{flair_rolled_min}..{flair_rolled_max}] 超出安全範圍（0–{MAX_SAFE_HERO_FLAIR_ROLLED}，且下限不可高於上限）"
            ),
            Lang::ZhCn => format!(
                "才华临场区间（flair）[{flair_rolled_min}..{flair_rolled_max}] 超出安全范围（0–{MAX_SAFE_HERO_FLAIR_ROLLED}，且下限不能高于上限）"
            ),
            Lang::En => format!(
                "flair band [{flair_rolled_min}..{flair_rolled_max}] is out of safe bounds (0–{MAX_SAFE_HERO_FLAIR_ROLLED}, flair_min <= flair_max)"
            ),
            Lang::Ko => format!(
                "flair 구간 [{flair_rolled_min}..{flair_rolled_max}] 값이 안전 범위(0–{MAX_SAFE_HERO_FLAIR_ROLLED}, flair_min <= flair_max)를 벗어났습니다"
            ),
            Lang::Ja => format!(
                "flair の範囲（{flair_rolled_min}～{flair_rolled_max}）が安全範囲（0～{MAX_SAFE_HERO_FLAIR_ROLLED}、下限は上限以下）外です"
            ),
        });
    }
    let drib_rolled_floor = parts[5]
        .parse::<i32>()
        .map_err(|_| msg_not_integer(lang, "drib_floor", parts[5]))?;
    if !(0..=MAX_SAFE_HERO_DRIB_FLOOR).contains(&drib_rolled_floor) {
        return Err(msg_out_of_range(
            lang,
            "drib_floor",
            drib_rolled_floor,
            0,
            MAX_SAFE_HERO_DRIB_FLOOR,
        ));
    }
    let ft_rolled_floor = parts[6]
        .parse::<i32>()
        .map_err(|_| msg_not_integer(lang, "ft_floor", parts[6]))?;
    if !(0..=MAX_SAFE_HERO_FT_FLOOR).contains(&ft_rolled_floor) {
        return Err(msg_out_of_range(
            lang,
            "ft_floor",
            ft_rolled_floor,
            0,
            MAX_SAFE_HERO_FT_FLOOR,
        ));
    }
    let salt_lock = HeroSaltLockMode::parse_token(parts[7])
        .ok_or_else(|| msg_invalid_choice(lang, "salt_lock", parts[7], HERO_SALT_LOCK_CHOICES))?;
    let rare_prob_pct = parts[8]
        .parse::<u8>()
        .map_err(|_| msg_not_u8(lang, "rare_pct", parts[8], 33, 100))?;
    if !(33..=100).contains(&rare_prob_pct) {
        return Err(msg_out_of_range(
            lang,
            "rare_pct",
            i32::from(rare_prob_pct),
            33,
            100,
        ));
    }
    let zone_mask = parse_zone_tokens_lang(parts[9], lang)?;
    let ppm_mask = parse_hero_ppm_tokens_lang(parts[10], lang)?;

    Ok((
        kind,
        HeroPresetSpec {
            raw_flair_floor,
            flair_rolled_min,
            flair_rolled_max,
            drib_rolled_floor,
            ft_rolled_floor,
            salt_lock,
            rare_prob_pct,
            zone_mask,
            ppm_mask,
        },
    ))
}

fn parse_hero_player_directive(
    parts: &[&str],
    note: Option<String>,
    lang: Lang,
) -> Result<HeroPlayerEntry, String> {
    if parts.len() < 2 {
        return Err(msg_expected_syntax(lang, HERO_PLAYER_SYNTAX));
    }
    let pid = crate::vocab::player_id_label(lang);
    let uid = parts[1].parse::<u32>().map_err(|_| {
        let raw = parts[1];
        match lang {
            Lang::ZhTw => format!("{pid}「{raw}」無效（須為 1–4294967294 的整數）"),
            Lang::ZhCn => format!("{pid}“{raw}”无效（须为 1–4294967294 之间的正整数）"),
            Lang::En => format!("invalid {pid} \"{raw}\" (expected a whole number from 1 to 4294967294)"),
            Lang::Ko => format!("잘못된 {pid}(\"{raw}\")입니다 (1~4294967294 사이의 정수여야 합니다)"),
            Lang::Ja => format!("{pid}「{raw}」は無効です（1～4294967294の整数で指定してください）"),
        }
    })?;
    if uid == 0 || uid == u32::MAX {
        return Err(match lang {
            Lang::ZhTw => format!("{pid} {uid} 是引擎保留值（不可使用 0 與 4294967295）"),
            Lang::ZhCn => format!("{pid} {uid} 是引擎保留值（不可使用 0 与 4294967295）"),
            Lang::En => format!(
                "{pid} {uid} is a reserved engine value (0 and 4294967295 are disallowed)"
            ),
            Lang::Ko => format!(
                "{pid} {uid} 값은 엔진 예약값입니다 (0과 4294967295는 사용할 수 없음)"
            ),
            Lang::Ja => format!("{pid} {uid} はエンジンの予約値です（0 と 4294967295 は使用不可）"),
        });
    }

    let mut kv_start = 2usize;
    let preset = if parts.len() >= 3 && !parts[2].contains('=') {
        kv_start = 3;
        HeroPresetKind::parse_token(parts[2]).ok_or_else(|| {
            msg_invalid_choice(lang, "hero preset", parts[2], HERO_PRESET_CHOICES)
        })?
    } else {
        HeroPresetKind::Showman
    };

    let mut entry = HeroPlayerEntry::new(uid, preset);
    entry.note = note.filter(|s| !s.is_empty());

    for &tok in &parts[kv_start..] {
        let Some((k, v)) = tok.split_once('=') else {
            return Err(match lang {
                Lang::ZhTw => format!(
                    "多餘的位置參數「{tok}」（請用 key=value，例如 archetype=samba）"
                ),
                Lang::ZhCn => format!(
                    "多余的未命名参数“{tok}”（请使用 key=value，例如 archetype=samba）"
                ),
                Lang::En => format!(
                    "unexpected positional token \"{tok}\" (use key=value, e.g. archetype=samba)"
                ),
                Lang::Ko => format!(
                    "잘못된 위치의 항목 \"{tok}\"입니다 (key=value 형식 사용, 예: archetype=samba)"
                ),
                Lang::Ja => format!(
                    "予期しない位置引数「{tok}」（key=value 形式で指定、例：archetype=samba）"
                ),
            });
        };
        match k.to_ascii_lowercase().as_str() {
            "archetype" | "style" => {
                entry.archetype = HeroArchetype::parse_token(v).ok_or_else(|| {
                    msg_invalid_choice(
                        lang,
                        "archetype",
                        v,
                        &["default", "samba", "street", "acrobat"],
                    )
                })?;
            }
            "gk" | "allow_gk" => {
                entry.allow_gk = parse_bool_flag(v, k, lang)?;
            }
            "carry" | "pmro" => {
                entry.carry = parse_bool_flag(v, k, lang)?;
            }
            "raw_flair" => {
                let rf = v
                    .parse::<u8>()
                    .map_err(|_| msg_invalid_value(lang, "raw_flair", v))?;
                if rf > MAX_SAFE_HERO_RAW_FLAIR {
                    return Err(msg_raw_flair_exceeds(lang, rf));
                }
                entry.raw_flair_override = Some(rf);
            }
            "flair" => {
                entry.flair_band_override = Some(parse_flair_band(v, lang)?);
            }
            "drib" => {
                let d = v
                    .parse::<i32>()
                    .map_err(|_| msg_invalid_value(lang, "drib", v))?;
                if !(0..=MAX_SAFE_HERO_DRIB_FLOOR).contains(&d) {
                    return Err(msg_out_of_range(lang, "drib", d, 0, MAX_SAFE_HERO_DRIB_FLOOR));
                }
                entry.drib_floor_override = Some(d);
            }
            "ft" => {
                let ft = v
                    .parse::<i32>()
                    .map_err(|_| msg_invalid_value(lang, "ft", v))?;
                if !(0..=MAX_SAFE_HERO_FT_FLOOR).contains(&ft) {
                    return Err(msg_out_of_range(lang, "ft", ft, 0, MAX_SAFE_HERO_FT_FLOOR));
                }
                entry.ft_floor_override = Some(ft);
            }
            "salt" | "salt_lock" => {
                entry.salt_lock_override = Some(
                    HeroSaltLockMode::parse_token(v)
                        .ok_or_else(|| msg_invalid_choice(lang, "salt", v, HERO_SALT_LOCK_CHOICES))?,
                );
            }
            "rare" | "rare_pct" => {
                let rp = v
                    .parse::<u8>()
                    .map_err(|_| msg_invalid_value(lang, "rare", v))?;
                if !(33..=100).contains(&rp) {
                    return Err(msg_out_of_range(lang, "rare", i32::from(rp), 33, 100));
                }
                entry.rare_prob_override = Some(rp);
            }
            "zone" => {
                entry.zone_mask_override = Some(parse_zone_tokens_lang(v, lang)?);
            }
            "ppm" => {
                entry.ppm_override = Some(parse_hero_ppm_tokens_lang(v, lang)?);
            }
            other => {
                return Err(match lang {
                    Lang::ZhTw => format!("無法辨識的 hero_player 選項「{other}」"),
                    Lang::ZhCn => format!("无法识别的 hero_player 选项“{other}”"),
                    Lang::En => format!("unknown hero_player option \"{other}\""),
                    Lang::Ko => format!("알 수 없는 hero_player 옵션 \"{other}\""),
                    Lang::Ja => format!("不明な hero_player オプション「{other}」"),
                });
            }
        }
    }

    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::test_support::assert_localized;

    #[test]
    fn round_trip_serialize_and_parse_strict() {
        let mut cfg = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        cfg.showman.flair_rolled_min = 86;
        let mut p1 = HeroPlayerEntry::new(2000123456, HeroPresetKind::Showman);
        p1.archetype = HeroArchetype::Samba;
        p1.carry = true;
        p1.note = Some("Wonderkid".to_string());

        let mut p2 = HeroPlayerEntry::new(3_000_000_001, HeroPresetKind::Overload);
        p2.allow_gk = true;
        p2.flair_band_override = Some((98, 105));
        p2.rare_prob_override = Some(85);
        p2.note = Some("High-bit u32 UID".to_string());

        cfg.players.push(p1);
        cfg.players.push(p2);

        let text = cfg.serialize();
        let parsed = HeroConfig::parse_strict(&text).expect("serialized config must parse");
        assert_eq!(parsed, cfg);
        assert!(!parsed.validate().has_errors());
    }

    #[test]
    fn rejects_duplicate_uid_with_both_line_numbers() {
        let text = "hero_mode on\nhero_player 12345 steady\nhero_player 12345 showman\n";
        let errs = HeroConfig::parse_strict(text).expect_err("duplicate UID must fail");
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].line, 3);
        assert!(errs[0].message.contains("line 2"));
        assert!(errs[0].message.contains("line 3"));
    }

    #[test]
    fn rejects_sentinel_uids_and_flair_above_105() {
        let bad = "hero_mode on\nhero_player 0 showman\nhero_player 4294967295 steady\nhero_player 999 overload flair=95..120\n";
        let errs = HeroConfig::parse_strict(bad).expect_err("sentinels and >=120 must fail");
        assert_eq!(errs.len(), 3);
    }

    #[test]
    fn salt_lock_probability_math_exact() {
        let mut spec = HeroPresetSpec::DEFAULT_OVERLOAD;
        spec.rare_prob_pct = 33;
        assert!(spec.salt_lock_probability(false) < 1e-6);
        spec.rare_prob_pct = 75;
        assert!((spec.salt_lock_probability(false) - 0.625).abs() < 1e-6);
        // Zone adds +15 -> 90% -> p = (2.7 - 1)/2 = 0.85
        assert!((spec.salt_lock_probability(true) - 0.85).abs() < 1e-6);
        // High user rare_prob_pct (96..=100) must NEVER downgrade to 95% under Zone!
        spec.rare_prob_pct = 98;
        assert!((spec.salt_lock_probability(true) - 0.97).abs() < 1e-6);
        spec.rare_prob_pct = 100;
        assert!((spec.salt_lock_probability(true) - 1.0).abs() < 1e-6);
        spec.salt_lock = HeroSaltLockMode::Off;
        assert_eq!(spec.salt_lock_probability(true), 0.0);
    }

    #[test]
    fn warns_when_mod3_salt_lock_paired_with_raw_flair_below_98() {
        let text = "hero_mode on\nhero_player 12345 overload raw_flair=80\n";
        let cfg = HeroConfig::parse_strict(text).expect("valid syntax");
        let rep = cfg.validate_lang(Lang::En);
        assert!(!rep.has_errors());
        assert!(
            rep.warnings
                .iter()
                .any(|w| w.contains("Rare Boost") && w.contains("Base Flair Floor set to 80")),
            "expected warning for Rare Boost with Base Flair Floor < 98, got {:?}",
            rep.warnings
        );
    }

    #[test]
    fn parses_js_studio_golden_vectors_with_zero_errors() {
        let vectors = [
            "hero_mode on\nhero_preset showman 98 70 70 25 6 off 33 none PMtt\nhero_player 2000123456 showman   # ClampedMin\n",
            "hero_mode on\nhero_player 3000000001 overload archetype=samba gk=1 carry=1\n",
            "hero_mode on\nhero_player 2000123456 steady\n",
            "hero_mode on\nhero_preset overload 98 95 105 30 6 on_ball_mod3 100 trailing,clutch75,crowd_1vn PMtt,PMoo,PMok,PMBM,PMpo\nhero_player 2000111222 overload archetype=street carry=1   # Hero\n",
        ];
        for (idx, v) in vectors.iter().enumerate() {
            let parsed = HeroConfig::parse_strict(v)
                .unwrap_or_else(|e| panic!("golden vector #{idx} failed parse_strict: {e:?}"));
            let rep = parsed.validate_lang(Lang::En);
            assert!(
                !rep.has_errors(),
                "golden vector #{idx} had validation errors: {:?}",
                rep.errors
            );
        }
    }

    #[test]
    fn resolve_player_separates_carry_pmro_and_archetype() {
        let text = "hero_mode on\nhero_player 777 showman archetype=street carry=1\n";
        let cfg = HeroConfig::parse_strict(text).unwrap();
        let res = cfg.resolve_player(777).unwrap();
        assert!(res.request_carry_pmro);
        assert_eq!(
            res.spec.ppm_mask,
            HERO_PPM_PMTT | HERO_PPM_PMBM | HERO_PPM_PMPO
        );
        assert_eq!(res.spec.ppm_mask & HERO_PPM_PMRO, 0);
    }

    // ---- validate_lang: every diagnostic kind in all 5 languages ----

    /// One config per diagnostic kind: `(label, config, is_warning, pinned English text)`.
    fn validate_cases() -> Vec<(&'static str, HeroConfig, bool, &'static str)> {
        let roster = |mode: HeroMode, uids: &[u32]| HeroConfig {
            mode,
            players: uids
                .iter()
                .map(|&uid| HeroPlayerEntry::new(uid, HeroPresetKind::Steady))
                .collect(),
            ..HeroConfig::default()
        };
        let steady = |edit: fn(&mut HeroPresetSpec)| {
            let mut cfg = HeroConfig::default();
            edit(&mut cfg.steady);
            cfg
        };
        let over_limit: Vec<u32> = (1..=65).collect();
        let mut carry = roster(HeroMode::On, &[7]);
        carry.players[0].carry = true;
        let mut salt = HeroConfig::default();
        salt.overload.raw_flair_floor = 80;
        vec![
            (
                "roster_over_limit",
                roster(HeroMode::Off, &over_limit),
                false,
                "Hero list size (65) exceeds the limit of 64.",
            ),
            (
                "roster_over_recommended",
                roster(HeroMode::Observe, &[1, 2, 3, 4, 5, 6]),
                true,
                "6 players on the hero list (5 or fewer recommended for match pacing).",
            ),
            (
                "sentinel_uid",
                roster(HeroMode::Off, &[0]),
                false,
                "Hero list entry #1 uses reserved Player ID 0 (not allowed).",
            ),
            (
                "duplicate_uid",
                roster(HeroMode::Off, &[7, 7]),
                false,
                "Duplicate hero Player ID 7 (entries #1 and #2).",
            ),
            (
                "carry_warning",
                carry,
                true,
                "Player ID 7 has \"Runs With Ball Often\" enabled; in a match it applies only to attacking positions (rating 15+).",
            ),
            (
                "raw_flair_floor",
                steady(|s| s.raw_flair_floor = 101),
                false,
                "Subtle preset: Base Flair Floor (101) exceeds the maximum of 100.",
            ),
            (
                "flair_rolled_band",
                steady(|s| s.flair_rolled_max = 106),
                false,
                "Subtle preset: Live Flair band (64–106) is outside the safe range (0–105, and minimum cannot exceed maximum).",
            ),
            (
                "drib_rolled_floor",
                steady(|s| s.drib_rolled_floor = 31),
                false,
                "Subtle preset: Live Dribbling Floor (31) is out of range (0–30).",
            ),
            (
                "ft_rolled_floor",
                steady(|s| s.ft_rolled_floor = 13),
                false,
                "Subtle preset: Live First Touch Floor (13) is out of range (0–12).",
            ),
            (
                "rare_prob_pct",
                steady(|s| s.rare_prob_pct = 32),
                false,
                "Subtle preset: Rare Rate (32) is out of range (33–100).",
            ),
            (
                "salt_lock_warning",
                salt,
                true,
                "All-Out preset: Rare Boost is enabled with Base Flair Floor set to 80 (below 98). FM27 requires Flair 98 or higher for the top vanilla Rare Rate (33%), so lower values cannot reach the target Rare Rate.",
            ),
            (
                "zone_mask",
                steady(|s| s.zone_mask = 0x80),
                false,
                "Subtle preset: Clutch Boost contains unsupported trigger conditions.",
            ),
            (
                "ppm_mask",
                steady(|s| s.ppm_mask = 1 << 1),
                false,
                "Subtle preset: Player Traits contain unsupported entries.",
            ),
        ]
    }

    /// Returns `(is_warning, text)` for a config built to raise exactly one diagnostic.
    fn single_validate_diagnostic(label: &str, cfg: &HeroConfig, lang: Lang) -> (bool, String) {
        let mut rep = cfg.validate_lang(lang);
        assert_eq!(
            rep.errors.len() + rep.warnings.len(),
            1,
            "[{label}] expected exactly one {lang:?} diagnostic, got {rep:?}"
        );
        match rep.errors.pop() {
            Some(e) => (false, e),
            None => (true, rep.warnings.remove(0)),
        }
    }

    #[test]
    fn validate_lang_english_messages_are_pinned() {
        for (label, cfg, is_warning, expected_en) in validate_cases() {
            assert_eq!(
                single_validate_diagnostic(label, &cfg, Lang::En),
                (is_warning, expected_en.to_string()),
                "[{label}] English text changed"
            );
        }
    }

    #[test]
    fn zh_tw_messages_write_game_terms_in_traditional_characters() {
        use crate::lang::test_support::assert_traditional_zh_tw;
        for (label, cfg, _, _) in validate_cases() {
            let (_, msg) = single_validate_diagnostic(label, &cfg, Lang::ZhTw);
            assert_traditional_zh_tw(label, &msg);
        }
        for (text, _, _) in parse_error_cases() {
            let errs = HeroConfig::parse_strict_lang(&text, Lang::ZhTw).expect_err("must fail");
            for e in errs {
                assert_traditional_zh_tw(&text, &e.message);
            }
        }
    }

    #[test]
    fn player_diagnostics_name_the_player_id_and_the_trait_never_the_codes() {
        use crate::vocab::{PlayerTrait, player_id_label, player_trait_name};
        for (label, cfg, _, _) in validate_cases() {
            if !matches!(label, "sentinel_uid" | "duplicate_uid" | "carry_warning") {
                continue;
            }
            for lang in Lang::ALL {
                let (_, msg) = single_validate_diagnostic(label, &cfg, lang);
                assert!(msg.contains(player_id_label(lang)), "[{label}] {lang:?}: {msg}");
                for code in ["UID", "PMro", "bit 51", "carry"] {
                    assert!(!msg.contains(code), "[{label}] {lang:?} shows {code}: {msg}");
                }
                if label == "carry_warning" {
                    let carry = player_trait_name(PlayerTrait::RunsWithBallOften, lang);
                    assert!(msg.contains(carry), "[{label}] {lang:?}: {msg}");
                    assert!(msg.contains("15"), "[{label}] {lang:?}: {msg}");
                }
            }
        }
        for (text, _, _) in parse_error_cases() {
            if !text.starts_with("hero_player 5\n") && text != "hero_player abc" && text != "hero_player 0" {
                continue;
            }
            for lang in Lang::ALL {
                let errs = HeroConfig::parse_strict_lang(&text, lang).expect_err("must fail");
                let msg = &errs[0].message;
                assert!(msg.contains(player_id_label(lang)), "{text:?} {lang:?}: {msg}");
                assert!(!msg.contains("UID"), "{text:?} {lang:?}: {msg}");
            }
        }
    }

    #[test]
    fn validate_lang_localizes_every_diagnostic_in_all_five_languages() {
        for (label, cfg, is_warning, _) in validate_cases() {
            assert_localized(label, |lang| {
                let (got_warning, msg) = single_validate_diagnostic(label, &cfg, lang);
                assert_eq!(got_warning, is_warning, "[{label}] severity differs in {lang:?}");
                msg
            });
        }
    }

    #[test]
    fn validate_diagnostics_never_leak_internal_codes_or_english_preset_tokens() {
        for (label, cfg, _, _) in validate_cases() {
            for lang in Lang::ALL {
                let (_, msg) = single_validate_diagnostic(label, &cfg, lang);
                for code in [
                    "hero_player",
                    "hero steady",
                    "hero showman",
                    "hero overload",
                    "raw_flair_floor",
                    "raw_Flair",
                    "flair_rolled",
                    "drib_rolled_floor",
                    "ft_rolled_floor",
                    "rare_prob_pct",
                    "salt_lock",
                    "on_ball_mod3",
                    "denom=",
                    "zone_mask",
                    "ppm_mask",
                    "PPM",
                    "bits",
                    "位元",
                    "비트",
                    "ビット",
                    "0..=",
                    "LM/RM",
                ] {
                    assert!(!msg.contains(code), "[{label}] {lang:?} leaks {code}: {msg}");
                }
                if lang == Lang::ZhCn {
                    assert!(!msg.contains('「') && !msg.contains('」'), "[{label}] zh-CN corner quotes: {msg}");
                }
            }
        }
    }

    #[test]
    fn parse_strict_diagnostics_avoid_rust_types_bits_ppm_and_zh_cn_corner_quotes() {
        for (text, _, _) in parse_error_cases() {
            for lang in Lang::ALL {
                let errs = HeroConfig::parse_strict_lang(&text, lang).expect_err("must fail");
                for err in errs {
                    for code in [
                        "valid u8",
                        "有效的 u8",
                        "유효한 u8",
                        "有効な u8",
                        "32-bit",
                        "32 位元",
                        "32비트",
                        "32 ビット",
                        "PPM",
                        "0..=",
                    ] {
                        assert!(!err.message.contains(code), "{text:?} {lang:?} shows {code}: {}", err.message);
                    }
                    if lang == Lang::ZhCn {
                        assert!(
                            !err.message.contains('「') && !err.message.contains('」'),
                            "{text:?} zh-CN corner quotes: {}",
                            err.message
                        );
                    }
                }
            }
        }
    }

    // ---- parse_strict / parse_strict_lang: every error kind ----

    /// One input per parse-error kind: `(text, 1-based error line, pinned English message)`.
    fn parse_error_cases() -> Vec<(String, usize, &'static str)> {
        // `hero_preset` with exactly one field replaced by a bad token (index 1..=10).
        let preset = |idx: usize, bad: &str| {
            let mut parts = vec![
                "hero_preset", "steady", "98", "64", "80", "6", "6", "off", "33", "none", "none",
            ];
            parts[idx] = bad;
            parts.join(" ")
        };
        let player = |opt: &str| format!("hero_player 5 showman {opt}");
        let sixty_five: String = (1..=65).map(|uid| format!("hero_player {uid}\n")).collect();
        const ZONE_UNKNOWN: &str =
            "unknown zone trigger \"bogus\" (allowed: none, all, trailing, clutch75, crowd_1vn)";
        const PPM_UNKNOWN: &str =
            "unknown player trait \"bogus\" (allowed: none, PMtt, PMoo, PMok, PMBM, PMpo, PMro)";
        vec![
            // Top-level directives
            ("hero_mode".into(), 1, "expected `hero_mode <off|observe|on>`"),
            (
                "hero_mode maybe".into(),
                1,
                "invalid hero_mode \"maybe\" (expected off, observe, or on)",
            ),
            (
                "bogus 1".into(),
                1,
                "unknown directive \"bogus\" (expected hero_mode, hero_preset, or hero_player)",
            ),
            (
                "hero_player 5\nhero_player 5".into(),
                2,
                "duplicate hero Player ID 5 (first defined on line 1, duplicated on line 2)",
            ),
            (
                sixty_five,
                65,
                "hero list has 65 players, exceeding the maximum of 64",
            ),
            // hero_preset
            (
                "hero_preset steady".into(),
                1,
                "expected `hero_preset <steady|showman|overload> <raw_flair> <flair_min> <flair_max> <drib_floor> <ft_floor> <off|on_ball_mod3> <rare_pct> <zone> <ppm>`",
            ),
            (
                preset(1, "bogus"),
                1,
                "invalid preset \"bogus\" (expected steady, showman, or overload)",
            ),
            (
                preset(2, "x"),
                1,
                "raw_flair \"x\" must be a whole number from 0 to 100",
            ),
            (preset(2, "101"), 1, "raw_flair 101 exceeds 100"),
            (preset(3, "x"), 1, "flair_min \"x\" is not an integer"),
            (preset(4, "x"), 1, "flair_max \"x\" is not an integer"),
            (
                preset(4, "106"),
                1,
                "flair band [64..106] is out of safe bounds (0–105, flair_min <= flair_max)",
            ),
            (preset(5, "x"), 1, "drib_floor \"x\" is not an integer"),
            (preset(5, "31"), 1, "drib_floor 31 is out of range (0–30)"),
            (preset(6, "x"), 1, "ft_floor \"x\" is not an integer"),
            (preset(6, "13"), 1, "ft_floor 13 is out of range (0–12)"),
            (
                preset(7, "bogus"),
                1,
                "invalid salt_lock \"bogus\" (expected off or on_ball_mod3)",
            ),
            (
                preset(8, "x"),
                1,
                "rare_pct \"x\" must be a whole number from 33 to 100",
            ),
            (preset(8, "32"), 1, "rare_pct 32 is out of range (33–100)"),
            (preset(9, "bogus"), 1, ZONE_UNKNOWN),
            (preset(10, "bogus"), 1, PPM_UNKNOWN),
            // hero_player
            (
                "hero_player".into(),
                1,
                "expected `hero_player <uid> [steady|showman|overload] [key=val ...]`",
            ),
            (
                "hero_player abc".into(),
                1,
                "invalid Player ID \"abc\" (expected a whole number from 1 to 4294967294)",
            ),
            (
                "hero_player 0".into(),
                1,
                "Player ID 0 is a reserved engine value (0 and 4294967295 are disallowed)",
            ),
            (
                "hero_player 5 bogus".into(),
                1,
                "invalid hero preset \"bogus\" (expected steady, showman, or overload)",
            ),
            (
                player("stray"),
                1,
                "unexpected positional token \"stray\" (use key=value, e.g. archetype=samba)",
            ),
            (
                player("archetype=bogus"),
                1,
                "invalid archetype \"bogus\" (expected default, samba, street, or acrobat)",
            ),
            (
                player("gk=maybe"),
                1,
                "invalid value for gk=\"maybe\" (expected 0|1|true|false)",
            ),
            (player("raw_flair=x"), 1, "invalid raw_flair \"x\""),
            (player("raw_flair=101"), 1, "raw_flair 101 exceeds 100"),
            (
                player("flair=85"),
                1,
                "invalid flair band \"85\" (expected <min>..<max>, e.g. 85..100)",
            ),
            (player("flair=x..100"), 1, "invalid flair min \"x\""),
            (player("flair=85..x"), 1, "invalid flair max \"x\""),
            (
                player("flair=95..120"),
                1,
                "flair band 95..120 out of safe range (0 <= min <= max <= 105)",
            ),
            (player("drib=x"), 1, "invalid drib \"x\""),
            (player("drib=31"), 1, "drib 31 is out of range (0–30)"),
            (player("ft=x"), 1, "invalid ft \"x\""),
            (player("ft=13"), 1, "ft 13 is out of range (0–12)"),
            (
                player("salt=bogus"),
                1,
                "invalid salt \"bogus\" (expected off or on_ball_mod3)",
            ),
            (player("rare=x"), 1, "invalid rare \"x\""),
            (player("rare=32"), 1, "rare 32 is out of range (33–100)"),
            (player("zone=bogus"), 1, ZONE_UNKNOWN),
            (player("ppm=bogus"), 1, PPM_UNKNOWN),
            (player("speed=1"), 1, "unknown hero_player option \"speed\""),
        ]
    }

    #[test]
    fn parse_strict_english_messages_are_pinned() {
        for (text, line, expected_en) in parse_error_cases() {
            let errs = HeroConfig::parse_strict(&text).expect_err(expected_en);
            assert_eq!(
                errs,
                vec![HeroParseError {
                    line,
                    message: expected_en.to_string()
                }],
                "English parse_strict diagnostics changed for {text:?}"
            );
        }
    }

    #[test]
    fn parse_strict_lang_localizes_every_error_in_all_five_languages() {
        for (text, line, expected_en) in parse_error_cases() {
            // `parse_strict` stays the English entry point used by the native hook.
            assert_eq!(
                HeroConfig::parse_strict_lang(&text, Lang::En),
                HeroConfig::parse_strict(&text),
                "parse_strict must equal parse_strict_lang(.., En) for {text:?}"
            );
            assert_localized(expected_en, |lang| {
                let mut errs = HeroConfig::parse_strict_lang(&text, lang).expect_err(expected_en);
                assert_eq!(errs.len(), 1, "expected one {lang:?} error for {text:?}: {errs:?}");
                let err = errs.remove(0);
                assert_eq!(err.line, line, "{lang:?} line number differs for {text:?}");
                err.message
            });
        }
    }

    #[test]
    fn parse_strict_lang_accepts_the_same_input_in_every_language() {
        let text = "\u{feff}hero_mode on\nhero_preset steady 98 64 80 6 6 off 33 none none\nhero_player 2000123456 overload archetype=samba gk=1 carry=1 raw_flair=99 flair=90..105 drib=30 ft=12 salt=mod3 rare=80 zone=all ppm=PMtt,PMro   # Wonderkid\n";
        let expected = HeroConfig::parse_strict(text).expect("valid heroes.cfg");
        assert_eq!(expected.players.len(), 1);
        for lang in Lang::ALL {
            assert_eq!(HeroConfig::parse_strict_lang(text, lang).as_ref(), Ok(&expected));
        }
    }

    #[test]
    fn heroes_cfg_file_name_is_pinned_and_reexported() {
        assert_eq!(HEROES_CFG_FILE_NAME, "heroes.cfg");
        assert_eq!(crate::HEROES_CFG_FILE_NAME, "heroes.cfg");
    }

    // ---- note sanitization ----

    #[test]
    fn serialize_sanitizes_note_control_chars_so_parse_strict_reads_it_back() {
        for dirty in [
            "Line one\nLine two",
            "Windows\r\nnewline",
            "Tab\tseparated",
            "x\nhero_player 999 overload",
            "x\nhero_mode off",
            "\n\nleading and trailing\r\n",
            "nul\0 bell\u{7} nel\u{85}",
            "\n\t\r\n",
        ] {
            let mut cfg = HeroConfig {
                mode: HeroMode::On,
                ..HeroConfig::default()
            };
            let mut noted = HeroPlayerEntry::new(12345, HeroPresetKind::Showman);
            noted.note = Some(dirty.to_string());
            cfg.players.push(noted);
            cfg.players
                .push(HeroPlayerEntry::new(67890, HeroPresetKind::Steady));

            let text = cfg.serialize();
            let parsed = HeroConfig::parse_strict(&text).unwrap_or_else(|errs| {
                panic!("note {dirty:?} broke heroes.cfg round-trip: {errs:?}\n{text}")
            });
            assert_eq!(parsed.mode, cfg.mode, "note {dirty:?} changed hero_mode");
            assert_eq!(
                parsed.players.iter().map(|p| p.uid).collect::<Vec<_>>(),
                vec![12345, 67890],
                "note {dirty:?} changed the roster"
            );
            let note = parsed.players[0].note.clone().unwrap_or_default();
            assert!(
                !note.chars().any(char::is_control),
                "note {dirty:?} kept a control character: {note:?}"
            );
        }
    }

    #[test]
    fn note_control_char_runs_become_one_space_and_are_trimmed() {
        let mut p = HeroPlayerEntry::new(12345, HeroPresetKind::Showman);
        p.note = Some("  A\r\nB\tC  D \n".to_string());
        assert_eq!(p.format_directive(), "hero_player 12345 showman   # A B C  D");
        p.note = Some("\n\t\r\n".to_string());
        assert_eq!(p.format_directive(), "hero_player 12345 showman");
    }

    #[test]
    fn c7_clearing_pmro_from_ppm_override_disables_carry_and_round_trips_none() {
        let mut cfg = HeroConfig::parse_strict(
            "hero_mode on\nhero_player 77 showman carry=1 ppm=PMok,PMro\nhero_player 88 showman ppm=PMro\n",
        )
        .unwrap();
        assert!(cfg.resolve_player(77).unwrap().request_carry_pmro);
        assert!(cfg.resolve_player(88).unwrap().request_carry_pmro);

        // Simulate F1 Panel turning Carry OFF: carry=false + strip HERO_PPM_PMRO from ppm_override.
        for p in &mut cfg.players {
            p.carry = false;
            if let Some(mask) = p.ppm_override {
                p.ppm_override = Some(mask & !HERO_PPM_PMRO);
            }
        }
        let text = cfg.serialize();
        let reparsed = HeroConfig::parse_strict(&text).unwrap();
        let r77 = reparsed.resolve_player(77).unwrap();
        assert!(!r77.request_carry_pmro);
        assert_eq!(r77.spec.ppm_mask, HERO_PPM_PMOK);
        let r88 = reparsed.resolve_player(88).unwrap();
        assert!(!r88.request_carry_pmro);
        assert_eq!(r88.spec.ppm_mask, 0);
    }

    #[test]
    fn a5_resolve_player_with_preset_preserves_overrides_and_recomputes_pmro() {
        let mut cfg = HeroConfig::parse_strict(
            "hero_mode on\nhero_player 7 steady drib=10 raw_flair=88 ppm=PMok\n",
        )
        .unwrap();
        let preview = cfg.resolve_player_with_preset(7, Some(HeroPresetKind::Overload)).unwrap();
        assert_eq!(preview.preset, HeroPresetKind::Overload);
        assert_eq!(preview.spec.drib_rolled_floor, 10);
        assert_eq!(preview.spec.raw_flair_floor, 88);
        assert_eq!(preview.spec.ppm_mask, HERO_PPM_PMOK);
        assert_eq!(preview.spec.flair_rolled_min, HeroPresetSpec::DEFAULT_OVERLOAD.flair_rolled_min);
        assert!(!preview.request_carry_pmro);

        cfg.steady.ppm_mask = HERO_PPM_PMRO;
        cfg.players.push(HeroPlayerEntry::new(9, HeroPresetKind::Steady));
        assert!(cfg.resolve_player(9).unwrap().request_carry_pmro);
        assert!(!cfg.resolve_player_with_preset(9, Some(HeroPresetKind::Showman)).unwrap().request_carry_pmro);
    }
}
