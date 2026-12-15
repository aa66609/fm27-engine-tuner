//! Generates `sianim_patches/` ZIP entries with modified schemas, manifest, and zero-Node PowerShell scripts.

use crate::patch::diff::build_schema_diffs;
use crate::patch::ps1_scripts::{render_apply_ps1, render_revert_ps1};
use crate::patch::specs::{
    BACKUP_SUBDIR_REL, BytePatch, EXPECTED_PACK_SHA256, EXPECTED_PACK_SIZE, FM27_TARGET_VERSION,
    HIDDEN_PATCH_SPECS, SCHEMA_FEATURE_NAMES, SchemaTier, VANILLA_BASIC_WEIGHTS,
    VANILLA_FALLBACK_COST_THRESHOLD, VANILLA_FLAIR_WEIGHTS, VANILLA_RARE_WEIGHTS,
};
use crate::patch::state::SianimPatchConfig;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize)]
pub struct ManifestClipEntry {
    pub id: u32, pub clip_key: &'static str, pub name: &'static str, pub pack_path: &'static str,
    pub target_action: String, pub mode: Option<&'static str>, pub byte_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManifestBytePatch {
    pub clip_id: u32, pub clip_name: &'static str, pub offset: usize,
    pub hex_offset: String, pub before: u8, pub after: u8, pub note: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct KnownBytePatch { pub offset: usize, pub before: u8, pub after: u8 }

#[derive(Debug, Clone, Serialize)]
pub struct KnownClipPatchSpec {
    pub id: u32, pub name: &'static str,
    pub default_patches: Vec<KnownBytePatch>, pub alt_patches: Vec<KnownBytePatch>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VanillaSchemasSpec {
    pub fallback_cost_threshold: f64,
    pub feature_names: Vec<&'static str>,
    pub weights: BTreeMap<&'static str, Vec<f64>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PackPatchManifest {
    pub fm27_version: &'static str,
    pub expected_pack_sha256: &'static str,
    pub expected_pack_size: u64,
    pub backup_subdir: &'static str,
    pub modified_schemas: Vec<String>,
    pub selected_clips: Vec<ManifestClipEntry>,
    pub byte_patches: Vec<ManifestBytePatch>,
    pub known_clip_patches: Vec<KnownClipPatchSpec>,
    pub vanilla_schemas: VanillaSchemasSpec,
}

fn to_known_bytes(list: &[BytePatch]) -> Vec<KnownBytePatch> {
    list.iter().map(|p| KnownBytePatch { offset: p.offset, before: p.before, after: p.after }).collect()
}

fn build_vanilla_schemas_spec() -> VanillaSchemasSpec {
    let mut weights = BTreeMap::new();
    weights.insert(SchemaTier::Basic.file_name(), VANILLA_BASIC_WEIGHTS.to_vec());
    weights.insert(SchemaTier::Flair.file_name(), VANILLA_FLAIR_WEIGHTS.to_vec());
    weights.insert(SchemaTier::Rare.file_name(), VANILLA_RARE_WEIGHTS.to_vec());
    VanillaSchemasSpec {
        fallback_cost_threshold: VANILLA_FALLBACK_COST_THRESHOLD,
        feature_names: SCHEMA_FEATURE_NAMES.to_vec(),
        weights,
    }
}

/// Builds all `sianim_patches/` entries for inclusion in `package_mod_zip`.
pub fn build_zip_sianim_entries(
    cfg: &SianimPatchConfig,
    disk_vanilla: Option<&[(SchemaTier, String)]>,
) -> Vec<(String, Vec<u8>)> {
    let diffs = build_schema_diffs(cfg, disk_vanilla);
    let clips = cfg.resolved_hidden_clips();
    let patches = cfg.resolved_byte_patches();
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut modified_schemas = Vec::new();
    for diff in &diffs {
        if diff.changed {
            modified_schemas.push(diff.file_name.clone());
            entries.push((
                format!("sianim_patches/schemas/{}", diff.file_name),
                diff.rendered_json.as_bytes().to_vec(),
            ));
        }
    }
    let known_clip_patches = HIDDEN_PATCH_SPECS
        .iter()
        .map(|s| KnownClipPatchSpec {
            id: s.id,
            name: s.name,
            default_patches: to_known_bytes(s.default_patches),
            alt_patches: to_known_bytes(s.alt_patches),
        })
        .collect();
    let manifest = PackPatchManifest {
        fm27_version: FM27_TARGET_VERSION,
        expected_pack_sha256: EXPECTED_PACK_SHA256,
        expected_pack_size: EXPECTED_PACK_SIZE,
        backup_subdir: BACKUP_SUBDIR_REL,
        modified_schemas,
        selected_clips: clips
            .iter()
            .map(|c| ManifestClipEntry {
                id: c.id, clip_key: c.clip_key, name: c.name, pack_path: c.pack_path,
                target_action: c.target_action.clone(), mode: c.mode, byte_count: c.patches.len(),
            })
            .collect(),
        byte_patches: patches
            .iter()
            .map(|p| ManifestBytePatch {
                clip_id: p.clip_id, clip_name: p.clip_name, offset: p.offset,
                hex_offset: format!("0x{:x}", p.offset), before: p.before, after: p.after, note: p.note,
            })
            .collect(),
        known_clip_patches,
        vanilla_schemas: build_vanilla_schemas_spec(),
    };
    let manifest_json = format!(
        "{}\n",
        serde_json::to_string_pretty(&manifest).unwrap_or_else(|_| "{}".to_string())
    );
    entries.push(("sianim_patches/pack_patch_manifest.json".to_string(), manifest_json.into_bytes()));
    entries.push(("sianim_patches/apply_sianim_patches.ps1".to_string(), render_apply_ps1().into_bytes()));
    entries.push(("sianim_patches/revert_sianim_patches.ps1".to_string(), render_revert_ps1().into_bytes()));
    entries
}
