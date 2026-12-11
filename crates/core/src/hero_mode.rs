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
    /// Recommended default: clearly exceeds Superstar T3 (`Flair_rolled [85..100]`, `drib=16`), no salt lock.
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
    /// Floor for `Dribbling_rolled (+0x1E74)` (`0..=20`; `6` = exact entry gate, `16+` = elite).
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
            let clean = note.trim();
            if !clean.is_empty() {
                out.push_str(&format!("   # {clean}"));
            }
        }
        out
    }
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
        let entry = self.find_player(uid)?;
        let mut spec = self.preset_spec(entry.preset);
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
            preset: entry.preset,
            spec,
            allow_gk: entry.allow_gk,
            request_carry_pmro,
        })
    }

    /// Strict parser used by the native hook hot-reloader and export cross-checkers.
    /// Rejects unknown directives, duplicate UIDs (citing both line numbers), sentinel UIDs,
    /// and any unsafe out-of-range values.
    pub fn parse_strict(text: &str) -> Result<Self, Vec<HeroParseError>> {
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
                            message: "expected `hero_mode <off|observe|on>`".to_string(),
                        });
                        continue;
                    }
                    match HeroMode::parse_token(parts[1]) {
                        Some(mode) => cfg.mode = mode,
                        None => errors.push(HeroParseError {
                            line: line_no,
                            message: format!(
                                "invalid hero_mode \"{}\" (expected off, observe, or on)",
                                parts[1]
                            ),
                        }),
                    }
                }
                "hero_preset" => match parse_hero_preset_directive(&parts) {
                    Ok((kind, spec)) => {
                        *cfg.preset_spec_mut(kind) = spec;
                    }
                    Err(msg) => errors.push(HeroParseError {
                        line: line_no,
                        message: msg,
                    }),
                },
                "hero_player" => match parse_hero_player_directive(&parts, note_part) {
                    Ok(entry) => {
                        if let Some(&prev_line) = seen_uids.get(&entry.uid) {
                            errors.push(HeroParseError {
                                line: line_no,
                                message: format!(
                                    "duplicate hero UID {} (first defined on line {prev_line}, duplicated on line {line_no})",
                                    entry.uid
                                ),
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
                    message: format!(
                        "unknown directive \"{other}\" (expected hero_mode, hero_preset, or hero_player)"
                    ),
                }),
            }
        }

        if cfg.players.len() > MAX_HERO_PLAYERS {
            errors.push(HeroParseError {
                line: text.lines().count().max(1),
                message: format!(
                    "hero player count {} exceeds maximum {MAX_HERO_PLAYERS}",
                    cfg.players.len()
                ),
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

        for (name, spec) in [
            ("steady", self.steady),
            ("showman", self.showman),
            ("overload", self.overload),
        ] {
            validate_spec(name, spec, lang, &mut rep);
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
                _ => format!(
                    "Hero roster size {} exceeds limit {MAX_HERO_PLAYERS}",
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
                _ => format!(
                    "{} hero players configured ({RECOMMENDED_HERO_PLAYERS} or fewer recommended for match pacing)",
                    self.players.len()
                ),
            });
        }

        let mut seen = BTreeMap::<u32, usize>::new();
        for (idx, p) in self.players.iter().enumerate() {
            if p.uid == 0 || p.uid == u32::MAX {
                rep.errors.push(format!(
                    "hero_player #{} uses sentinel UID {} (not allowed)",
                    idx + 1,
                    p.uid
                ));
            } else if let Some(prev) = seen.insert(p.uid, idx + 1) {
                rep.errors.push(format!(
                    "duplicate hero UID {} (entries #{prev} and #{})",
                    p.uid,
                    idx + 1
                ));
            }
            if let Some(resolved) = self.resolve_player(p.uid) {
                validate_spec(&format!("uid {}", p.uid), resolved.spec, lang, &mut rep);
                if self.mode == HeroMode::On && resolved.request_carry_pmro {
                    rep.warnings.push(match lang {
                        Lang::ZhTw => format!(
                            "UID {} 啟用了 carry (PMro bit 51)，執行期將僅對自然進攻位 (>=15) 生效",
                            p.uid
                        ),
                        Lang::ZhCn => format!(
                            "UID {} 启用了 carry (PMro bit 51)，运行期将仅对自然进攻位 (>=15) 生效",
                            p.uid
                        ),
                        _ => format!(
                            "UID {} enables carry (PMro bit 51); runtime gates it to natural attacking positions (>=15)",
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
        out.push_str("# FM27 Engine Tuner — Hero Mode (requires fm27_engine_hook.dll >= 2.2.0)\n");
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

fn validate_spec(
    label: &str,
    spec: HeroPresetSpec,
    lang: Lang,
    rep: &mut HeroValidationReport,
) {
    if spec.raw_flair_floor > MAX_SAFE_HERO_RAW_FLAIR {
        rep.errors.push(format!(
            "hero {label}: raw_flair_floor={} exceeds {MAX_SAFE_HERO_RAW_FLAIR}",
            spec.raw_flair_floor
        ));
    }
    if spec.flair_rolled_min < 0
        || spec.flair_rolled_max > MAX_SAFE_HERO_FLAIR_ROLLED
        || spec.flair_rolled_min > spec.flair_rolled_max
    {
        rep.errors.push(match lang {
            Lang::ZhTw => format!(
                "hero {label}: flair_rolled 區間 [{}..{}] 超出安全上限 (0..={MAX_SAFE_HERO_FLAIR_ROLLED}，須嚴格 < 120)",
                spec.flair_rolled_min, spec.flair_rolled_max
            ),
            _ => format!(
                "hero {label}: flair_rolled band [{}..{}] out of safe bounds (0..={MAX_SAFE_HERO_FLAIR_ROLLED}, strictly < 120)",
                spec.flair_rolled_min, spec.flair_rolled_max
            ),
        });
    }
    if !(0..=MAX_SAFE_HERO_DRIB_FLOOR).contains(&spec.drib_rolled_floor) {
        rep.errors.push(format!(
            "hero {label}: drib_rolled_floor={} out of range (0..={MAX_SAFE_HERO_DRIB_FLOOR})",
            spec.drib_rolled_floor
        ));
    }
    if !(0..=MAX_SAFE_HERO_FT_FLOOR).contains(&spec.ft_rolled_floor) {
        rep.errors.push(format!(
            "hero {label}: ft_rolled_floor={} out of range (0..={MAX_SAFE_HERO_FT_FLOOR})",
            spec.ft_rolled_floor
        ));
    }
    if !(33..=100).contains(&spec.rare_prob_pct) {
        rep.errors.push(format!(
            "hero {label}: rare_prob_pct={} out of range (33..=100)",
            spec.rare_prob_pct
        ));
    }
    if spec.salt_lock == HeroSaltLockMode::OnBallMod3 && spec.raw_flair_floor < 98 {
        rep.warnings.push(match lang {
            Lang::ZhTw => format!(
                "hero {label}: 啟用 salt_lock=on_ball_mod3 但 raw_flair_floor={} (< 98)；FM27 僅於 raw_Flair >= 98 時使用 denom=3，較低 raw_Flair 將無法達到目標 RARE 機率",
                spec.raw_flair_floor
            ),
            Lang::ZhCn => format!(
                "hero {label}: 启用 salt_lock=on_ball_mod3 但 raw_flair_floor={} (< 98)；FM27 仅在 raw_Flair >= 98 时使用 denom=3，较低 raw_Flair 将无法达到目标 RARE 概率",
                spec.raw_flair_floor
            ),
            _ => format!(
                "hero {label}: salt_lock=on_ball_mod3 with raw_flair_floor={} (< 98); FM27 only uses denom=3 at raw_Flair >= 98, so lower raw_Flair will not reach the target RARE probability",
                spec.raw_flair_floor
            ),
        });
    }
    if (spec.zone_mask & !ALLOWED_HERO_ZONE_MASK) != 0 {
        rep.errors.push(format!(
            "hero {label}: zone_mask {:#x} contains unsupported bits",
            spec.zone_mask
        ));
    }
    if (spec.ppm_mask & !ALLOWED_HERO_PPM_MASK) != 0 {
        rep.errors.push(format!(
            "hero {label}: ppm_mask {:#x} contains unsupported PPM bits",
            spec.ppm_mask
        ));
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

pub fn parse_zone_tokens(raw: &str) -> Result<u8, String> {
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
                return Err(format!(
                    "unknown zone trigger \"{other}\" (allowed: none, all, trailing, clutch75, crowd_1vn)"
                ));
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

pub fn parse_hero_ppm_tokens(raw: &str) -> Result<u64, String> {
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
                return Err(format!(
                    "unknown hero PPM token \"{other}\" (allowed: none, PMtt, PMoo, PMok, PMBM, PMpo, PMro)"
                ));
            }
        }
    }
    Ok(mask)
}

fn parse_bool_flag(raw: &str, key: &str) -> Result<bool, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => Err(format!("invalid boolean for {key}=\"{other}\" (expected 0|1|true|false)")),
    }
}

fn parse_flair_band(raw: &str) -> Result<(i32, i32), String> {
    let (a, b) = raw
        .split_once("..")
        .or_else(|| raw.split_once('-'))
        .ok_or_else(|| format!("invalid flair band \"{raw}\" (expected <min>..<max>, e.g. 85..100)"))?;
    let lo = a
        .trim()
        .parse::<i32>()
        .map_err(|_| format!("invalid flair min \"{a}\""))?;
    let hi = b
        .trim()
        .parse::<i32>()
        .map_err(|_| format!("invalid flair max \"{b}\""))?;
    if lo < 0 || hi > MAX_SAFE_HERO_FLAIR_ROLLED || lo > hi {
        return Err(format!(
            "flair band {lo}..{hi} out of safe range (0 <= min <= max <= {MAX_SAFE_HERO_FLAIR_ROLLED})"
        ));
    }
    Ok((lo, hi))
}

fn parse_hero_preset_directive(parts: &[&str]) -> Result<(HeroPresetKind, HeroPresetSpec), String> {
    if parts.len() != 11 {
        return Err(
            "expected `hero_preset <steady|showman|overload> <raw_flair> <flair_min> <flair_max> <drib_floor> <ft_floor> <off|on_ball_mod3> <rare_pct> <zone> <ppm>`"
                .to_string(),
        );
    }
    let kind = HeroPresetKind::parse_token(parts[1]).ok_or_else(|| {
        format!(
            "invalid preset \"{}\" (expected steady, showman, or overload)",
            parts[1]
        )
    })?;
    let raw_flair_floor = parts[2]
        .parse::<u8>()
        .map_err(|_| format!("raw_flair \"{}\" is not a valid u8", parts[2]))?;
    if raw_flair_floor > MAX_SAFE_HERO_RAW_FLAIR {
        return Err(format!(
            "raw_flair {raw_flair_floor} exceeds {MAX_SAFE_HERO_RAW_FLAIR}"
        ));
    }
    let flair_rolled_min = parts[3]
        .parse::<i32>()
        .map_err(|_| format!("flair_min \"{}\" is not an integer", parts[3]))?;
    let flair_rolled_max = parts[4]
        .parse::<i32>()
        .map_err(|_| format!("flair_max \"{}\" is not an integer", parts[4]))?;
    if flair_rolled_min < 0
        || flair_rolled_max > MAX_SAFE_HERO_FLAIR_ROLLED
        || flair_rolled_min > flair_rolled_max
    {
        return Err(format!(
            "flair band [{flair_rolled_min}..{flair_rolled_max}] out of safe bounds (0..={MAX_SAFE_HERO_FLAIR_ROLLED})"
        ));
    }
    let drib_rolled_floor = parts[5]
        .parse::<i32>()
        .map_err(|_| format!("drib_floor \"{}\" is not an integer", parts[5]))?;
    if !(0..=MAX_SAFE_HERO_DRIB_FLOOR).contains(&drib_rolled_floor) {
        return Err(format!(
            "drib_floor {drib_rolled_floor} out of range (0..={MAX_SAFE_HERO_DRIB_FLOOR})"
        ));
    }
    let ft_rolled_floor = parts[6]
        .parse::<i32>()
        .map_err(|_| format!("ft_floor \"{}\" is not an integer", parts[6]))?;
    if !(0..=MAX_SAFE_HERO_FT_FLOOR).contains(&ft_rolled_floor) {
        return Err(format!(
            "ft_floor {ft_rolled_floor} out of range (0..={MAX_SAFE_HERO_FT_FLOOR})"
        ));
    }
    let salt_lock = HeroSaltLockMode::parse_token(parts[7])
        .ok_or_else(|| format!("invalid salt_lock \"{}\" (expected off or on_ball_mod3)", parts[7]))?;
    let rare_prob_pct = parts[8]
        .parse::<u8>()
        .map_err(|_| format!("rare_pct \"{}\" is not a valid u8", parts[8]))?;
    if !(33..=100).contains(&rare_prob_pct) {
        return Err(format!("rare_pct {rare_prob_pct} out of range (33..=100)"));
    }
    let zone_mask = parse_zone_tokens(parts[9])?;
    let ppm_mask = parse_hero_ppm_tokens(parts[10])?;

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
) -> Result<HeroPlayerEntry, String> {
    if parts.len() < 2 {
        return Err("expected `hero_player <uid> [steady|showman|overload] [key=val ...]`".to_string());
    }
    let uid = parts[1]
        .parse::<u32>()
        .map_err(|_| format!("invalid UID \"{}\" (expected unsigned 32-bit integer)", parts[1]))?;
    if uid == 0 || uid == u32::MAX {
        return Err(format!(
            "UID {uid} is a reserved engine sentinel (0 and 4294967295 are disallowed)"
        ));
    }

    let mut kv_start = 2usize;
    let preset = if parts.len() >= 3 && !parts[2].contains('=') {
        kv_start = 3;
        HeroPresetKind::parse_token(parts[2]).ok_or_else(|| {
            format!(
                "invalid hero preset \"{}\" (expected steady, showman, or overload)",
                parts[2]
            )
        })?
    } else {
        HeroPresetKind::Showman
    };

    let mut entry = HeroPlayerEntry::new(uid, preset);
    entry.note = note.filter(|s| !s.is_empty());

    for &tok in &parts[kv_start..] {
        let Some((k, v)) = tok.split_once('=') else {
            return Err(format!(
                "unexpected positional token \"{tok}\" (use key=value, e.g. archetype=samba)"
            ));
        };
        match k.to_ascii_lowercase().as_str() {
            "archetype" | "style" => {
                entry.archetype = HeroArchetype::parse_token(v).ok_or_else(|| {
                    format!(
                        "invalid archetype \"{v}\" (expected default, samba, street, or acrobat)"
                    )
                })?;
            }
            "gk" | "allow_gk" => {
                entry.allow_gk = parse_bool_flag(v, k)?;
            }
            "carry" | "pmro" => {
                entry.carry = parse_bool_flag(v, k)?;
            }
            "raw_flair" => {
                let rf = v
                    .parse::<u8>()
                    .map_err(|_| format!("invalid raw_flair \"{v}\""))?;
                if rf > MAX_SAFE_HERO_RAW_FLAIR {
                    return Err(format!("raw_flair {rf} exceeds {MAX_SAFE_HERO_RAW_FLAIR}"));
                }
                entry.raw_flair_override = Some(rf);
            }
            "flair" => {
                entry.flair_band_override = Some(parse_flair_band(v)?);
            }
            "drib" => {
                let d = v
                    .parse::<i32>()
                    .map_err(|_| format!("invalid drib \"{v}\""))?;
                if !(0..=MAX_SAFE_HERO_DRIB_FLOOR).contains(&d) {
                    return Err(format!("drib {d} out of range (0..={MAX_SAFE_HERO_DRIB_FLOOR})"));
                }
                entry.drib_floor_override = Some(d);
            }
            "ft" => {
                let ft = v
                    .parse::<i32>()
                    .map_err(|_| format!("invalid ft \"{v}\""))?;
                if !(0..=MAX_SAFE_HERO_FT_FLOOR).contains(&ft) {
                    return Err(format!("ft {ft} out of range (0..={MAX_SAFE_HERO_FT_FLOOR})"));
                }
                entry.ft_floor_override = Some(ft);
            }
            "salt" | "salt_lock" => {
                entry.salt_lock_override = Some(HeroSaltLockMode::parse_token(v).ok_or_else(|| {
                    format!("invalid salt \"{v}\" (expected off or on_ball_mod3)")
                })?);
            }
            "rare" | "rare_pct" => {
                let rp = v
                    .parse::<u8>()
                    .map_err(|_| format!("invalid rare \"{v}\""))?;
                if !(33..=100).contains(&rp) {
                    return Err(format!("rare {rp} out of range (33..=100)"));
                }
                entry.rare_prob_override = Some(rp);
            }
            "zone" => {
                entry.zone_mask_override = Some(parse_zone_tokens(v)?);
            }
            "ppm" => {
                entry.ppm_override = Some(parse_hero_ppm_tokens(v)?);
            }
            other => {
                return Err(format!("unknown hero_player option \"{other}\""));
            }
        }
    }

    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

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
                .any(|w| w.contains("on_ball_mod3") && w.contains("raw_flair_floor=80")),
            "expected warning for on_ball_mod3 with raw_flair_floor < 98, got {:?}",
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
}
