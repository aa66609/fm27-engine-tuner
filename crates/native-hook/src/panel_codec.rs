use fm27_tuner_core::{
    HeroArchetype, HeroBackup, HeroConfig, HeroFileError, HeroFileInvalid, HeroFileIoStep,
    HeroPlayerEntry, HeroPresetSpec, HeroSaltLockMode, Lang, LeverConfig,
    MAX_SAFE_HERO_FLAIR_ROLLED, MatchScope, StarFlairMode, StarTier, StarTierRule, vocab,
};

use crate::hot_reload::HotHeroStatus;
use crate::panel_json::JsonBuf;

mod decode;
pub use decode::{decode_apply_op, decode_hero_config};

pub fn lang_from_u8(code: u8) -> Lang {
    match code {
        0 => Lang::ZhTw,
        1 => Lang::ZhCn,
        2 => Lang::En,
        3 => Lang::Ko,
        4 => Lang::Ja,
        _ => Lang::En,
    }
}

pub fn backup_str(backup: HeroBackup) -> &'static str {
    match backup {
        HeroBackup::NotNeeded => "not_needed",
        HeroBackup::Created => "created",
        HeroBackup::AlreadyBackedUp => "already_backed_up",
        HeroBackup::KeptExisting => "kept_existing",
    }
}

pub fn invalid_kind_str(invalid: &HeroFileInvalid) -> &'static str {
    match invalid {
        HeroFileInvalid::NotUtf8 => "not_utf8",
        HeroFileInvalid::LoneCarriageReturn => "lone_cr",
        HeroFileInvalid::Parse(_) => "parse",
    }
}

pub fn invalid_first_error(invalid: &HeroFileInvalid, lang: Lang) -> String {
    match invalid {
        HeroFileInvalid::Parse(errs) if !errs.is_empty() => {
            let e = &errs[0];
            match lang {
                Lang::ZhTw | Lang::ZhCn => format!("第 {} 行：{}", e.line, e.message),
                Lang::En => format!("line {}: {}", e.line, e.message),
                Lang::Ko => format!("{}번째 줄: {}", e.line, e.message),
                Lang::Ja => format!("{}行目：{}", e.line, e.message),
            }
        }
        _ => invalid.message(lang),
    }
}

fn io_step_str(step: HeroFileIoStep) -> &'static str {
    match step {
        HeroFileIoStep::Read => "read",
        HeroFileIoStep::Lock => "lock",
        HeroFileIoStep::Backup => "backup",
        HeroFileIoStep::WriteTemp => "write_temp",
        HeroFileIoStep::Replace => "replace",
        HeroFileIoStep::TargetReadOnly => "target_read_only",
    }
}

pub fn write_preset_spec(b: &mut JsonBuf, spec: &HeroPresetSpec) {
    b.begin_obj();
    b.kv_u64("raw_flair_floor", spec.raw_flair_floor as u64);
    b.kv_i64("flair_rolled_min", spec.flair_rolled_min as i64);
    b.kv_i64("flair_rolled_max", spec.flair_rolled_max as i64);
    b.kv_i64("drib_rolled_floor", spec.drib_rolled_floor as i64);
    b.kv_i64("ft_rolled_floor", spec.ft_rolled_floor as i64);
    b.kv_str("salt_lock", spec.salt_lock.as_str());
    b.kv_u64("rare_prob_pct", spec.rare_prob_pct as u64);
    b.kv_u64("zone_mask", spec.zone_mask as u64);
    b.kv_u64("ppm_mask", spec.ppm_mask);
    b.end_obj();
}

pub fn write_player_entry(b: &mut JsonBuf, p: &HeroPlayerEntry) {
    b.begin_obj();
    b.kv_u64("uid", p.uid as u64);
    b.kv_str("preset", p.preset.as_str());
    b.kv_str("archetype", p.archetype.as_str());
    b.kv_bool("allow_gk", p.allow_gk);
    b.kv_bool("carry", p.carry);
    b.kv_opt_u64("raw_flair_override", p.raw_flair_override.map(u64::from));
    match p.flair_band_override {
        Some((lo, hi)) => {
            b.kv_begin_arr("flair_band_override");
            b.val_i64(lo as i64);
            b.val_i64(hi as i64);
            b.end_arr();
        }
        None => b.kv_null("flair_band_override"),
    }
    b.kv_opt_i64("drib_floor_override", p.drib_floor_override.map(i64::from));
    b.kv_opt_i64("ft_floor_override", p.ft_floor_override.map(i64::from));
    b.kv_opt_str(
        "salt_lock_override",
        p.salt_lock_override.map(HeroSaltLockMode::as_str),
    );
    b.kv_opt_u64("rare_prob_override", p.rare_prob_override.map(u64::from));
    b.kv_opt_u64("zone_mask_override", p.zone_mask_override.map(u64::from));
    b.kv_opt_u64("ppm_override", p.ppm_override);
    b.kv_opt_str("note", p.note.as_deref());
    b.end_obj();
}

pub fn write_hero_config(b: &mut JsonBuf, cfg: &HeroConfig) {
    b.begin_obj();
    b.kv_str("mode", cfg.mode.as_str());
    b.key("steady");
    write_preset_spec(b, &cfg.steady);
    b.key("showman");
    write_preset_spec(b, &cfg.showman);
    b.key("overload");
    write_preset_spec(b, &cfg.overload);
    b.kv_begin_arr("players");
    for p in &cfg.players {
        write_player_entry(b, p);
    }
    b.end_arr();
    b.end_obj();
}

pub fn encode_hero_file_error(err: &HeroFileError, lang: Lang) -> String {
    let mut b = JsonBuf::new();
    b.begin_obj();
    b.kv_bool("ok", false);
    match err {
        HeroFileError::Busy => b.kv_str("error_kind", "busy"),
        HeroFileError::ExistingInvalid(inv) => {
            b.kv_str("error_kind", "existing_invalid");
            b.kv_str("invalid_kind", invalid_kind_str(inv));
            b.kv_str("first_error", &invalid_first_error(inv, lang));
        }
        HeroFileError::ReservedUid(uid) => {
            b.kv_str("error_kind", "reserved_uid");
            b.kv_u64("uid", *uid as u64);
        }
        HeroFileError::Rejected(msgs) => {
            b.kv_str("error_kind", "rejected");
            b.kv_opt_str("first_error", msgs.first().map(String::as_str));
        }
        HeroFileError::Full => b.kv_str("error_kind", "full"),
        HeroFileError::Conflict => b.kv_str("error_kind", "conflict"),
        HeroFileError::ChangedDuringWrite => b.kv_str("error_kind", "changed_during_write"),
        HeroFileError::Io(io_err) => {
            b.kv_str("error_kind", "io");
            b.kv_str("io_step", io_step_str(io_err.step));
            b.kv_opt_i64("os_code", io_err.os_code.map(i64::from));
        }
    }
    b.kv_str("message", &err.message(lang));
    b.end_obj();
    b.into_string()
}

pub fn encode_simple_error(kind: &str, message: &str) -> String {
    let mut b = JsonBuf::new();
    b.begin_obj();
    b.kv_bool("ok", false);
    b.kv_str("error_kind", kind);
    b.kv_str("message", message);
    b.end_obj();
    b.into_string()
}

pub fn custom_override_count(p: &HeroPlayerEntry) -> usize {
    usize::from(p.raw_flair_override.is_some())
        + usize::from(p.flair_band_override.is_some())
        + usize::from(p.drib_floor_override.is_some())
        + usize::from(p.ft_floor_override.is_some())
        + usize::from(p.salt_lock_override.is_some())
        + usize::from(p.rare_prob_override.is_some())
        + usize::from(p.zone_mask_override.is_some())
        + usize::from(p.ppm_override.is_some())
        + usize::from(p.carry)
        + usize::from(p.allow_gk)
        + usize::from(p.archetype != HeroArchetype::Default)
}

pub fn write_resolved_targets(b: &mut JsonBuf, cfg: &HeroConfig) {
    b.kv_str("mode", cfg.mode.as_str());
    b.kv_begin_arr("players");
    for entry in &cfg.players {
        let Some(res) = cfg.resolve_player(entry.uid) else {
            continue;
        };
        let (lo_raw, hi_raw) = res.spec.effective_flair_band(false);
        let hi = hi_raw.clamp(0, MAX_SAFE_HERO_FLAIR_ROLLED);
        let lo = lo_raw.clamp(0, hi);
        let (clo_raw, chi_raw) = res.spec.effective_flair_band(true);
        let chi = chi_raw.clamp(0, MAX_SAFE_HERO_FLAIR_ROLLED);
        let clo = clo_raw.clamp(0, chi);
        let rare = res.spec.rare_prob_pct;
        let clutch_rare = rare.saturating_add(15).min(95).max(rare);
        b.begin_obj();
        b.kv_u64("uid", entry.uid as u64);
        b.kv_str("preset", entry.preset.as_str());
        b.kv_opt_str("note", entry.note.as_deref());
        b.kv_u64("custom_count", custom_override_count(entry) as u64);
        b.kv_u64("raw_flair_floor", res.spec.raw_flair_floor as u64);
        b.kv_i64("flair_min", lo as i64);
        b.kv_i64("flair_max", hi as i64);
        b.kv_i64("clutch_flair_min", clo as i64);
        b.kv_i64("clutch_flair_max", chi as i64);
        b.kv_i64("drib_floor", res.spec.drib_rolled_floor as i64);
        b.kv_i64("ft_floor", res.spec.ft_rolled_floor as i64);
        b.kv_str("salt_lock", res.spec.salt_lock.as_str());
        b.kv_u64("rare_prob_pct", rare as u64);
        b.kv_u64("clutch_rare_prob_pct", clutch_rare as u64);
        b.kv_u64("zone_mask", res.spec.zone_mask as u64);
        b.kv_bool("allow_gk", res.allow_gk);
        b.kv_bool("carry", res.request_carry_pmro);
        b.end_obj();
    }
    b.end_arr();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookRuntimeSnapshot {
    pub api_version: u32,
    pub started: bool,
    pub start_code: i32,
    pub disabled: bool,
    pub hooks: (bool, bool, bool),
}

pub fn encode_hook_state(
    rt: HookRuntimeSnapshot,
    hero_status: Option<&HotHeroStatus>,
    levers: Option<&LeverConfig>,
    lang: Lang,
) -> String {
    let mut b = JsonBuf::new();
    b.begin_obj();
    b.kv_bool("ok", true);
    b.kv_str("version", env!("CARGO_PKG_VERSION"));
    b.kv_u64("api_version", rt.api_version as u64);
    b.kv_bool("started", rt.started);
    b.kv_i64("start_code", rt.start_code as i64);
    b.kv_bool("disabled", rt.disabled);
    b.kv_begin_obj("hooks");
    b.kv_bool("vtable20", rt.hooks.0);
    b.kv_bool("pressing", rt.hooks.1);
    b.kv_bool("commentary", rt.hooks.2);
    b.end_obj();
    match hero_status {
        Some(hs) => {
            b.kv_str("hero_path", &hs.hero_path.to_string_lossy());
            b.kv_begin_obj("hero_loaded");
            b.kv_str("mode", hs.mode.as_str());
            b.kv_u64("player_count", hs.player_count as u64);
            b.kv_bool("stale_invalid", hs.stale_invalid);
            b.end_obj();
        }
        None => {
            b.kv_null("hero_path");
            b.kv_null("hero_loaded");
        }
    }
    match levers {
        Some(lv) => {
            let star = &lv.star_flair;
            let mode = star.mode;
            let star_enabled = !rt.disabled && mode.is_enabled();
            let ui_mode = match mode {
                StarFlairMode::PressingOnly | StarFlairMode::CommentaryOnly => {
                    StarFlairMode::BeyondCap
                }
                other => other,
            };
            let mode_label = vocab::star_flair_mode_name(ui_mode, lang).unwrap_or(mode.as_str());
            let scope_label = vocab::match_scope_name(lv.scope, lang);
            b.kv_begin_obj("star_boost");
            b.kv_str("mode", mode.as_str());
            b.kv_str("mode_label", mode_label);
            b.kv_bool("enabled", star_enabled);
            b.kv_str(
                "scope",
                match lv.scope {
                    MatchScope::All => "all",
                    MatchScope::WatchedOnly => "watched_only",
                },
            );
            b.kv_str("scope_label", scope_label);
            write_star_tier_rule(&mut b, "t1", StarTier::T1, &star.t1, mode, star_enabled, lang);
            write_star_tier_rule(&mut b, "t2", StarTier::T2, &star.t2, mode, star_enabled, lang);
            write_star_tier_rule(&mut b, "t3", StarTier::T3, &star.t3, mode, star_enabled, lang);
            b.end_obj();
        }
        None => b.kv_null("star_boost"),
    }
    b.end_obj();
    b.into_string()
}

fn write_star_tier_rule(
    b: &mut JsonBuf,
    key: &str,
    tier: StarTier,
    rule: &StarTierRule,
    mode: StarFlairMode,
    star_enabled: bool,
    lang: Lang,
) {
    let active = if !star_enabled {
        false
    } else if mode.uses_live_boost() {
        rule.flair_floor > 0 || rule.ppm_mask != 0 || rule.live_eff_flair > 0
    } else {
        rule.flair_floor > 0 || rule.ppm_mask != 0
    };
    let label = vocab::star_tier_label(tier, lang).unwrap_or(tier.as_str());
    b.kv_begin_obj(key);
    b.kv_str("label", label);
    b.kv_bool("active", active);
    b.kv_u64("min_ca", rule.min_ca as u64);
    b.kv_u64("min_reputation", rule.min_reputation as u64);
    b.kv_bool("require_both_ca_rep", rule.require_both_ca_rep);
    b.kv_u64("min_flair_raw", rule.min_flair_raw as u64);
    b.kv_u64("min_technique_raw", rule.min_technique_raw as u64);
    b.kv_u64("flair_floor", rule.flair_floor as u64);
    b.kv_i64("live_eff_flair", rule.live_eff_flair as i64);
    b.kv_u64("ppm_mask", rule.ppm_mask);
    b.end_obj();
}
