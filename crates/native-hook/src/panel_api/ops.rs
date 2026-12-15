use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use fm27_tuner_core::{
    HeroFileError, HeroFileFingerprint, HeroFileOutcome, HeroFileState, Lang, LeverConfig,
    hero_file, panel_i18n,
};

use crate::hot_reload::{HotHeroConfig, HotHeroStatus};
use crate::panel_codec::{
    HookRuntimeSnapshot, backup_str, decode_apply_op, decode_hero_config, encode_hero_file_error,
    encode_hook_state, encode_simple_error, invalid_first_error, invalid_kind_str,
    write_hero_config, write_resolved_targets,
};
use crate::panel_json::JsonBuf;

const MAX_FINGERPRINTS: usize = 64;

pub(crate) struct FingerprintStore {
    next_id: u64,
    entries: VecDeque<(u64, PathBuf, HeroFileFingerprint)>,
}

impl FingerprintStore {
    pub(crate) fn new() -> Self {
        Self {
            next_id: 1,
            entries: VecDeque::with_capacity(MAX_FINGERPRINTS),
        }
    }

    pub(crate) fn insert(&mut self, path: &Path, fp: HeroFileFingerprint) -> u64 {
        if let Some(pos) = self
            .entries
            .iter()
            .position(|(_, existing_path, existing_fp)| existing_path == path && existing_fp == &fp)
        {
            if let Some(entry) = self.entries.remove(pos) {
                let id = entry.0;
                self.entries.push_back(entry);
                return id;
            }
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        if self.entries.len() >= MAX_FINGERPRINTS {
            self.entries.pop_front();
        }
        self.entries.push_back((id, path.to_path_buf(), fp));
        id
    }

    pub(crate) fn get(&self, id: u64, path: &Path) -> Option<HeroFileFingerprint> {
        self.entries
            .iter()
            .find(|(k, p, _)| *k == id && p == path)
            .map(|(_, _, fp)| fp.clone())
    }
}

fn encode_write_outcome(outcome: &HeroFileOutcome) -> String {
    let mut b = JsonBuf::new();
    b.begin_obj();
    b.kv_bool("ok", true);
    b.kv_bool("changed", outcome.changed);
    b.kv_bool("created", outcome.created);
    b.kv_str("backup", backup_str(outcome.backup));
    b.key("config");
    write_hero_config(&mut b, &outcome.config);
    b.end_obj();
    b.into_string()
}

pub(crate) fn read_snapshot_for(
    hero_path: &Path,
    lang: Lang,
    store: &Mutex<FingerprintStore>,
) -> String {
    match hero_file::read_snapshot(hero_path, lang) {
        Ok(snap) => {
            let fp_id = store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(hero_path, snap.fingerprint);
            let mut b = JsonBuf::new();
            b.begin_obj();
            b.kv_bool("ok", true);
            b.kv_u64("fingerprint_id", fp_id);
            b.kv_str("hero_path", &hero_path.to_string_lossy());
            match &snap.state {
                HeroFileState::Missing => {
                    b.kv_str("state", "missing");
                    b.kv_null("config");
                }
                HeroFileState::Valid(cfg) => {
                    b.kv_str("state", "valid");
                    b.key("config");
                    write_hero_config(&mut b, cfg);
                }
                HeroFileState::Invalid(inv) => {
                    b.kv_str("state", "invalid");
                    b.kv_null("config");
                    b.kv_str("invalid_kind", invalid_kind_str(inv));
                    b.kv_str("first_error", &invalid_first_error(inv, lang));
                    b.kv_str("message", &inv.message(lang));
                }
            }
            b.end_obj();
            b.into_string()
        }
        Err(err) => encode_hero_file_error(&err, lang),
    }
}

pub(crate) fn apply_op_for(
    hero_path: &Path,
    hot: Option<&HotHeroConfig>,
    op_json: &str,
    lang: Lang,
    timeout: Duration,
) -> String {
    let (op, create_mode) = match decode_apply_op(op_json) {
        Ok(parsed) => parsed,
        Err(reason) => return encode_simple_error("bad_request", &reason),
    };
    match hero_file::apply_op(hero_path, &op, create_mode, lang, timeout) {
        Ok(outcome) => {
            if let Some(h) = hot {
                let _ = h.force_reload_now();
            }
            encode_write_outcome(&outcome)
        }
        Err(err) => encode_hero_file_error(&err, lang),
    }
}

pub(crate) fn replace_if_unchanged_for(
    hero_path: &Path,
    hot: Option<&HotHeroConfig>,
    fingerprint_id: u64,
    cfg_json: &str,
    lang: Lang,
    timeout: Duration,
    store: &Mutex<FingerprintStore>,
) -> String {
    let new_cfg = match decode_hero_config(cfg_json) {
        Ok(cfg) => cfg,
        Err(reason) => return encode_simple_error("bad_request", &reason),
    };
    let expected = match store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(fingerprint_id, hero_path)
    {
        Some(fp) => fp,
        None => return encode_hero_file_error(&HeroFileError::Conflict, lang),
    };
    match hero_file::replace_if_unchanged(hero_path, &expected, &new_cfg, lang, timeout) {
        Ok(outcome) => {
            if let Some(h) = hot {
                let _ = h.force_reload_now();
            }
            encode_write_outcome(&outcome)
        }
        Err(err) => encode_hero_file_error(&err, lang),
    }
}

pub(crate) fn resolve_targets_for(hero_path: &Path, lang: Lang) -> String {
    match hero_file::read_snapshot(hero_path, lang) {
        Ok(snap) => {
            let mut b = JsonBuf::new();
            b.begin_obj();
            b.kv_bool("ok", true);
            match &snap.state {
                HeroFileState::Missing => {
                    b.kv_str("state", "missing");
                    b.kv_str("mode", "off");
                    b.kv_begin_arr("players");
                    b.end_arr();
                }
                HeroFileState::Valid(cfg) => {
                    b.kv_str("state", "valid");
                    write_resolved_targets(&mut b, cfg);
                }
                HeroFileState::Invalid(inv) => {
                    b.kv_str("state", "invalid");
                    b.kv_str("invalid_kind", invalid_kind_str(inv));
                    b.kv_str("first_error", &invalid_first_error(inv, lang));
                    b.kv_str("message", &inv.message(lang));
                }
            }
            b.end_obj();
            b.into_string()
        }
        Err(err) => encode_hero_file_error(&err, lang),
    }
}

pub(crate) fn strings_json(lang: Lang) -> String {
    let mut b = JsonBuf::new();
    b.begin_obj();
    b.kv_bool("ok", true);
    b.kv_str("lang", lang.code());
    b.kv_begin_obj("strings");
    for (key, text) in panel_i18n::all_strings(lang) {
        b.kv_str(key, text);
    }
    b.end_obj();
    b.end_obj();
    b.into_string()
}

pub(crate) fn hook_state_for(
    rt: HookRuntimeSnapshot,
    hero_status: Option<&HotHeroStatus>,
    levers: Option<&LeverConfig>,
    lang: Lang,
) -> String {
    encode_hook_state(rt, hero_status, levers, lang)
}
