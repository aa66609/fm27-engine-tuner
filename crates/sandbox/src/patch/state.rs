//! `sianim` patch configuration, backup manifest, and strict disk fingerprint inspection.

use crate::patch::specs::{
    BACKUP_SUBDIR_REL, BytePatch, EXPECTED_PACK_SHA256, EXPECTED_PACK_SIZE, HIDDEN_PATCH_SPECS,
    HiddenPatchSpec, PassSkillTarget, ROOT_POS_DIR_FEATURE_INDEX, ROOT_POS_DIR_FEATURE_NAME,
    SIANIM_REL_DIR, SIANIM_REL_DIR_MACOS_APP, SIANIM_REL_DIR_MACOS_INNER, SchemaTier,
    SkillSchema, SkillsLongMode, builtin_vanilla_schema,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Baseline fingerprint and patch catalog used to validate `pack.cat`.
#[derive(Debug, Clone, Copy)]
pub struct PackBaseline<'a> {
    pub expected_sha256: &'a str,
    pub expected_size: u64,
    pub specs: &'a [HiddenPatchSpec],
}

impl PackBaseline<'static> {
    pub const FM27_2720: Self = Self {
        expected_sha256: EXPECTED_PACK_SHA256, expected_size: EXPECTED_PACK_SIZE, specs: HIDDEN_PATCH_SPECS,
    };
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupManifest {
    pub fm27_version: String,
    pub created_utc: String,
    pub pack_sha256: String,
    pub pack_size: u64,
    pub schema_sha256: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SchemaOverride {
    pub fallback_cost_threshold: Option<f64>,
    pub root_pos_dir_weight: Option<f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub feature_weights: BTreeMap<usize, f64>,
}

impl SchemaOverride {
    pub fn is_empty(&self) -> bool {
        self.fallback_cost_threshold.is_none() && self.root_pos_dir_weight.is_none() && self.feature_weights.is_empty()
    }

    pub fn apply_to(&self, vanilla: &SkillSchema) -> SkillSchema {
        let mut tuned = vanilla.clone();
        if let Some(t) = self.fallback_cost_threshold && t.is_finite() { tuned.fallback_cost_threshold = t.max(1.0); }
        if let Some(rpd) = self.root_pos_dir_weight && rpd.is_finite() {
            let pos = tuned.features.iter().position(|f| f.name == ROOT_POS_DIR_FEATURE_NAME)
                .unwrap_or(ROOT_POS_DIR_FEATURE_INDEX);
            if let Some(feat) = tuned.features.get_mut(pos) { feat.weight = rpd.max(0.0); }
        }
        for (&idx, &w) in &self.feature_weights {
            if w.is_finite() && w >= 0.0 && let Some(feat) = tuned.features.get_mut(idx) { feat.weight = w; }
        }
        tuned
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedHiddenClip {
    pub id: u32, pub clip_key: &'static str, pub name: &'static str, pub pack_path: &'static str,
    pub target_action: String, pub mode: Option<&'static str>, pub patches: Vec<BytePatch>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedBytePatch {
    pub clip_id: u32, pub clip_name: &'static str, pub offset: usize,
    pub before: u8, pub after: u8, pub note: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SianimPatchConfig {
    pub basic: SchemaOverride, pub flair: SchemaOverride, pub rare: SchemaOverride,
    pub enabled_hidden_ids: Vec<u32>, pub skills_long_mode: SkillsLongMode, pub pass_skill_target: PassSkillTarget,
}

impl SianimPatchConfig {
    pub fn schema_override(&self, tier: SchemaTier) -> &SchemaOverride {
        match tier { SchemaTier::Basic => &self.basic, SchemaTier::Flair => &self.flair, SchemaTier::Rare => &self.rare }
    }

    pub fn schema_override_mut(&mut self, tier: SchemaTier) -> &mut SchemaOverride {
        match tier { SchemaTier::Basic => &mut self.basic, SchemaTier::Flair => &mut self.flair, SchemaTier::Rare => &mut self.rare }
    }

    pub fn is_hidden_enabled(&self, id: u32) -> bool { self.enabled_hidden_ids.contains(&id) }

    pub fn apply_recommended(&mut self, enable_hidden: bool, enable_9999: bool) {
        self.apply_recommended_with(HIDDEN_PATCH_SPECS, enable_hidden, enable_9999);
    }

    pub fn apply_recommended_with(&mut self, specs: &[HiddenPatchSpec], enable_hidden: bool, enable_9999: bool) {
        if enable_hidden {
            for spec in specs {
                if !self.is_hidden_enabled(spec.id) { self.enabled_hidden_ids.push(spec.id); }
            }
        }
        if enable_9999 {
            for tier in SchemaTier::ALL {
                let slot = &mut self.schema_override_mut(tier).fallback_cost_threshold;
                if slot.is_none_or(|v| v < 9999.0) { *slot = Some(9999.0); }
            }
        }
    }

    pub fn toggle_hidden(&mut self, id: u32) {
        if let Some(pos) = self.enabled_hidden_ids.iter().position(|&x| x == id) { self.enabled_hidden_ids.remove(pos); }
        else if HIDDEN_PATCH_SPECS.iter().any(|s| s.id == id) { self.enabled_hidden_ids.push(id); }
    }

    pub fn effective_schema(&self, tier: SchemaTier, vanilla: Option<&SkillSchema>) -> SkillSchema {
        let fallback;
        let base = match vanilla { Some(v) => v, None => { fallback = builtin_vanilla_schema(tier); &fallback } };
        self.schema_override(tier).apply_to(base)
    }

    pub fn resolved_hidden_clips_with(&self, specs: &[HiddenPatchSpec]) -> Vec<ResolvedHiddenClip> {
        let mut seen = BTreeSet::new();
        self.enabled_hidden_ids.iter().copied().filter(|id| seen.insert(*id)).filter_map(|id| {
            let spec = specs.iter().find(|s| s.id == id)?;
            Some(ResolvedHiddenClip {
                id: spec.id, clip_key: spec.clip_key, name: spec.name, pack_path: spec.pack_path,
                target_action: spec.target_action_label(self.pass_skill_target),
                mode: (spec.id == 5130).then_some(self.skills_long_mode.as_str()),
                patches: spec.patches_for(self.skills_long_mode, self.pass_skill_target).to_vec(),
            })
        }).collect()
    }

    pub fn resolved_hidden_clips(&self) -> Vec<ResolvedHiddenClip> { self.resolved_hidden_clips_with(HIDDEN_PATCH_SPECS) }

    pub fn resolved_byte_patches_with(&self, specs: &[HiddenPatchSpec]) -> Vec<ResolvedBytePatch> {
        self.resolved_hidden_clips_with(specs).into_iter().flat_map(|c| {
            c.patches.into_iter().map(move |p| ResolvedBytePatch {
                clip_id: c.id, clip_name: c.name, offset: p.offset, before: p.before, after: p.after, note: p.note,
            })
        }).collect()
    }

    pub fn resolved_byte_patches(&self) -> Vec<ResolvedBytePatch> { self.resolved_byte_patches_with(HIDDEN_PATCH_SPECS) }

    pub fn has_any_changes(&self) -> bool {
        !self.resolved_hidden_clips().is_empty()
            || SchemaTier::ALL.iter().any(|&t| {
                let base = builtin_vanilla_schema(t);
                schemas_numerically_differ(&base, &self.schema_override(t).apply_to(&base))
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackupStatus {
    Absent,
    Valid { created_utc: Option<String>, pack_sha256: String },
    Corrupted { reason: String },
}

impl BackupStatus {
    pub fn is_valid(&self) -> bool { matches!(self, Self::Valid { .. }) }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SianimDiskStatus {
    MissingSianim,
    CodeSignedReadOnly,
    Vanilla2720,
    PatchedByTuner { backup_valid: bool, patched_clips: Vec<u32> },
    UnsupportedVersionLocked { observed_sha256: String },
}

/// Prefers loose resources, then accepts either the Steam depot or the app as the root.
pub fn sianim_dir(fm27_dir: &Path) -> PathBuf {
    [SIANIM_REL_DIR, SIANIM_REL_DIR_MACOS_APP, SIANIM_REL_DIR_MACOS_INNER]
        .into_iter()
        .map(|rel| fm27_dir.join(rel))
        .find(|dir| dir.is_dir())
        .unwrap_or_else(|| fm27_dir.join(SIANIM_REL_DIR))
}

fn inside_macos_bundle(dir: &Path) -> bool {
    dir.ancestors().any(|ancestor| {
        ancestor.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("app") || ext.eq_ignore_ascii_case("bundle"))
    })
}

/// Protects bundled resources even when accessed through a symlink or a copied app without its seal.
pub fn is_code_signed_sianim(fm27_dir: &Path) -> bool {
    let dir = sianim_dir(fm27_dir);
    inside_macos_bundle(&dir)
        || dir.canonicalize().is_ok_and(|resolved| inside_macos_bundle(&resolved))
        || dir.ancestors().take_while(|path| path.starts_with(fm27_dir))
            .any(|path| path.join("_CodeSignature/CodeResources").is_file())
}

pub fn pack_cat_path(fm27_dir: &Path) -> PathBuf { sianim_dir(fm27_dir).join("animations").join("pack.cat") }
pub fn schemas_dir(fm27_dir: &Path) -> PathBuf { sianim_dir(fm27_dir).join("schemas") }

/// Uses the macOS launcher root when installed, including before its first BepInEx run.
pub fn backup_dir_for_platform(fm27_dir: &Path, is_macos: bool) -> PathBuf {
    if is_macos {
        let launcher = fm27_dir.join("FM27-BepInEx");
        if launcher.join("BepInEx").is_dir() || launcher.is_dir() {
            return launcher.join(BACKUP_SUBDIR_REL);
        }
    }
    fm27_dir.join(BACKUP_SUBDIR_REL)
}

/// Resolves the native `sianim` backup directory for this installation.
pub fn backup_dir(fm27_dir: &Path) -> PathBuf {
    backup_dir_for_platform(fm27_dir, cfg!(target_os = "macos"))
}

pub fn compute_bytes_sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// Streams a file through `sha2::Sha256` in 256 KiB chunks and returns lowercase hex.
pub fn compute_file_sha256(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("Failed to open {} for SHA-256", path.display()))?;
    let (mut hasher, mut buf) = (Sha256::new(), vec![0u8; 256 * 1024]);
    loop {
        let n = file.read(&mut buf).with_context(|| format!("Failed to read {} for SHA-256", path.display()))?;
        if n == 0 { break; }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn schemas_numerically_differ(a: &SkillSchema, b: &SkillSchema) -> bool {
    (a.fallback_cost_threshold - b.fallback_cost_threshold).abs() > 1e-12
        || a.features.len() != b.features.len()
        || a.features.iter().zip(b.features.iter()).any(|(x, y)| x.name != y.name || (x.weight - y.weight).abs() > 1e-12)
}

pub fn inspect_backup_status(fm27_dir: &Path) -> BackupStatus {
    inspect_backup_status_with_baseline(fm27_dir, &PackBaseline::FM27_2720)
}

pub fn inspect_backup_status_with_baseline(fm27_dir: &Path, baseline: &PackBaseline<'_>) -> BackupStatus {
    let bdir = backup_dir(fm27_dir);
    let (pack, manifest_path) = (bdir.join("pack.cat"), bdir.join("manifest.json"));
    let any_schema = SchemaTier::ALL.iter().any(|t| bdir.join(t.file_name()).exists());
    if !pack.exists() && !manifest_path.exists() && !any_schema {
        return BackupStatus::Absent;
    }
    let Ok(meta) = fs::metadata(&pack) else {
        return BackupStatus::Corrupted { reason: "Missing pack.cat in backup".to_string() };
    };
    if meta.len() != baseline.expected_size {
        return BackupStatus::Corrupted { reason: format!("Backup pack.cat size {} != {}", meta.len(), baseline.expected_size) };
    }
    let sha = match compute_file_sha256(&pack) { Ok(s) => s, Err(e) => return BackupStatus::Corrupted { reason: e.to_string() } };
    if sha != baseline.expected_sha256 {
        return BackupStatus::Corrupted { reason: format!("Backup pack.cat SHA-256 mismatch: {sha}") };
    }
    let Ok(manifest_raw) = fs::read_to_string(&manifest_path) else {
        return BackupStatus::Corrupted { reason: "Missing manifest.json in backup".to_string() };
    };
    let Ok(manifest) = serde_json::from_str::<BackupManifest>(&manifest_raw) else {
        return BackupStatus::Corrupted { reason: "Invalid manifest.json in backup".to_string() };
    };
    if manifest.pack_sha256 != baseline.expected_sha256 || manifest.pack_size != baseline.expected_size {
        return BackupStatus::Corrupted { reason: "Backup manifest.json pack fingerprint mismatch".to_string() };
    }
    for tier in SchemaTier::ALL {
        let Ok(raw_bytes) = fs::read(bdir.join(tier.file_name())) else {
            return BackupStatus::Corrupted { reason: format!("Missing backup schema {}", tier.file_name()) };
        };
        let Ok(text) = std::str::from_utf8(&raw_bytes) else {
            return BackupStatus::Corrupted { reason: format!("Non-UTF-8 backup schema {}", tier.file_name()) };
        };
        let Ok(parsed) = serde_json::from_str::<SkillSchema>(text) else {
            return BackupStatus::Corrupted { reason: format!("Invalid JSON in backup schema {}", tier.file_name()) };
        };
        if schemas_numerically_differ(&parsed, &builtin_vanilla_schema(tier)) {
            return BackupStatus::Corrupted { reason: format!("Backup schema {} is not vanilla", tier.file_name()) };
        }
        let actual_sha = compute_bytes_sha256(&raw_bytes);
        if manifest.schema_sha256.get(tier.file_name()).map(String::as_str) != Some(actual_sha.as_str()) {
            return BackupStatus::Corrupted { reason: format!("Backup schema {} hash mismatch", tier.file_name()) };
        }
    }
    BackupStatus::Valid { created_utc: Some(manifest.created_utc), pack_sha256: sha }
}

enum LiveSchemasState { Vanilla, Modified, MissingOrInvalid }

fn inspect_live_schemas(fm27_dir: &Path, backup_valid: bool) -> LiveSchemasState {
    let (sdir, bdir) = (schemas_dir(fm27_dir), backup_dir(fm27_dir));
    let mut modified = false;
    for tier in SchemaTier::ALL {
        let Ok(raw_bytes) = fs::read(sdir.join(tier.file_name())) else { return LiveSchemasState::MissingOrInvalid; };
        let Ok(text) = std::str::from_utf8(&raw_bytes) else { return LiveSchemasState::MissingOrInvalid; };
        let Ok(parsed) = serde_json::from_str::<SkillSchema>(text) else { return LiveSchemasState::MissingOrInvalid; };
        if schemas_numerically_differ(&parsed, &builtin_vanilla_schema(tier)) {
            modified = true;
        } else if backup_valid && fs::read(bdir.join(tier.file_name())).ok().as_deref() != Some(raw_bytes.as_slice()) {
            modified = true;
        }
    }
    if modified { LiveSchemasState::Modified } else { LiveSchemasState::Vanilla }
}

pub fn inspect_sianim_disk_status(fm27_dir: &Path) -> SianimDiskStatus {
    inspect_sianim_disk_status_with_baseline(fm27_dir, &PackBaseline::FM27_2720)
}

pub fn inspect_sianim_disk_status_with_baseline(fm27_dir: &Path, baseline: &PackBaseline<'_>) -> SianimDiskStatus {
    let pack = pack_cat_path(fm27_dir);
    let Ok(meta) = fs::metadata(&pack) else { return SianimDiskStatus::MissingSianim; };
    if !meta.is_file() { return SianimDiskStatus::MissingSianim; }
    if is_code_signed_sianim(fm27_dir) { return SianimDiskStatus::CodeSignedReadOnly; }
    let Ok(sha) = compute_file_sha256(&pack) else { return SianimDiskStatus::MissingSianim; };
    let backup_valid = inspect_backup_status_with_baseline(fm27_dir, baseline).is_valid();
    if meta.len() == baseline.expected_size && sha == baseline.expected_sha256 {
        return match inspect_live_schemas(fm27_dir, backup_valid) {
            LiveSchemasState::Vanilla => SianimDiskStatus::Vanilla2720,
            LiveSchemasState::Modified => SianimDiskStatus::PatchedByTuner { backup_valid, patched_clips: Vec::new() },
            LiveSchemasState::MissingOrInvalid if backup_valid => {
                SianimDiskStatus::PatchedByTuner { backup_valid: true, patched_clips: Vec::new() }
            }
            LiveSchemasState::MissingOrInvalid => SianimDiskStatus::UnsupportedVersionLocked { observed_sha256: sha },
        };
    }
    if meta.len() == baseline.expected_size
        && let Ok(mut raw) = fs::read(&pack)
        && let Some(patched_clips) = detect_tuner_patched_clips(&mut raw, baseline)
    {
        return SianimDiskStatus::PatchedByTuner { backup_valid, patched_clips };
    }
    SianimDiskStatus::UnsupportedVersionLocked { observed_sha256: sha }
}

fn matches_all_after(buf: &[u8], patches: &[BytePatch]) -> bool {
    !patches.is_empty() && patches.iter().all(|p| buf.get(p.offset).copied() == Some(p.after))
}

/// Reads installed clips and schema overrides without validating the pack fingerprint.
pub fn inspect_live_sianim_patch(fm27_dir: &Path) -> Result<SianimPatchConfig> {
    inspect_live_sianim_patch_with_baseline(fm27_dir, &PackBaseline::FM27_2720)
}

pub fn inspect_live_sianim_patch_with_baseline(
    fm27_dir: &Path, baseline: &PackBaseline<'_>,
) -> Result<SianimPatchConfig> {
    let pack = pack_cat_path(fm27_dir);
    let raw = fs::read(&pack).with_context(|| format!("Failed to read {}", pack.display()))?;
    let mut cfg = SianimPatchConfig::default();
    for spec in baseline.specs {
        if matches_all_after(&raw, spec.alt_patches) {
            if spec.id == 5130 { cfg.skills_long_mode = SkillsLongMode::ModeA; }
            if spec.id == 4716 { cfg.pass_skill_target = PassSkillTarget::Kick; }
        } else if !matches_all_after(&raw, spec.default_patches) {
            continue;
        }
        cfg.enabled_hidden_ids.push(spec.id);
    }
    for tier in SchemaTier::ALL {
        let path = schemas_dir(fm27_dir).join(tier.file_name());
        let raw = fs::read_to_string(&path).with_context(|| format!("Failed to read {}", path.display()))?;
        let live = serde_json::from_str::<SkillSchema>(&raw).with_context(|| format!("Invalid JSON in {}", path.display()))?;
        let van = builtin_vanilla_schema(tier);
        ensure!(live.features.len() == van.features.len(), "Unexpected feature count in {}", path.display());
        let ov = cfg.schema_override_mut(tier);
        if (live.fallback_cost_threshold - van.fallback_cost_threshold).abs() > 1e-12 {
            ov.fallback_cost_threshold = Some(live.fallback_cost_threshold);
        }
        for (idx, (lf, vf)) in live.features.iter().zip(&van.features).enumerate() {
            ensure!(lf.name == vf.name, "Expected feature '{}' at index {idx} in {}", vf.name, path.display());
            if (lf.weight - vf.weight).abs() > 1e-12 {
                if idx == ROOT_POS_DIR_FEATURE_INDEX { ov.root_pos_dir_weight = Some(lf.weight); }
                else { ov.feature_weights.insert(idx, lf.weight); }
            }
        }
    }
    Ok(cfg)
}

fn detect_tuner_patched_clips(buf: &mut [u8], baseline: &PackBaseline<'_>) -> Option<Vec<u32>> {
    let mut matched = Vec::new();
    for spec in baseline.specs {
        let chosen = if matches_all_after(buf, spec.alt_patches) { Some(spec.alt_patches) }
            else if matches_all_after(buf, spec.default_patches) { Some(spec.default_patches) }
            else { None };
        if let Some(patches) = chosen {
            for p in patches { buf[p.offset] = p.before; }
            matched.push(spec.id);
        }
    }
    (!matched.is_empty() && compute_bytes_sha256(buf) == baseline.expected_sha256).then_some(matched)
}
