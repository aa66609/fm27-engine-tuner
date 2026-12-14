//! Read-only FM27 `sianim` archive catalog facade, search index, and on-demand clip decoder.

use super::action_pools::BasePoolSizes;
use super::bitreader::{
    CatRecord, DECODED_SPLINE_SLOTS, TrackEntry, decode_track, pack_record_slice,
    read_record_track_table, slice_spline_track,
};
use super::catalog_index::{
    BankStorage, LOCO_SPECS, index_loco_bank, index_pack_bank, load_skeletons_and_hashes,
    summarize_categories,
};
use super::loco_amd::{FrameRange, ranges_overlap};
use super::pack_cat::{action_enum_name, normalize_authored_out_dir, parse_slot91_meta};
use super::search_fold::matches_search_fold;
use super::skeleton::{SchemaDef, SkeletonData, load_vanilla_schemas};
use super::types::{
    AnimBankId, AnimCategoryId, AnimCategorySummary, AnimClipData, AnimClipMeta, AnimContactEvent,
    AnimGender, AnimSearchFilter, CatalogLoadStatus, DecodedTrack,
};
use anyhow::{Result, bail};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

/// Relative path from an FM27 installation root to `shared/data/sianim`.
pub const DEFAULT_SIANIM_REL_PATH: &str = "shared/data/sianim";

struct CatalogInner {
    sianim_dir: PathBuf,
    status: CatalogLoadStatus,
    banks: BTreeMap<AnimBankId, BankStorage>,
    node_hash_to_name: HashMap<u32, String>,
    male_skeleton: Option<SkeletonData>,
    female_skeleton: Option<SkeletonData>,
    vanilla_schemas: BTreeMap<u32, SchemaDef>,
    clips: Vec<AnimClipMeta>,
    clip_idx_by_key: HashMap<String, usize>,
    categories: Vec<AnimCategorySummary>,
    pack_count: usize,
    base_pools: BasePoolSizes,
    locomotion_count: usize,
    hidden_count: usize,
}

/// Strictly read-only FM27 `sianim` catalog covering `pack.cat`, locomotion banks, skeletons, and schemas.
pub struct AnimCatalog {
    inner: CatalogInner,
}

fn parse_clip_key(key: &str) -> Result<(AnimBankId, usize, Option<(u32, u32)>)> {
    let mut parts = key.split(':');
    let bank_str = parts.next().unwrap_or("");
    let bank = AnimBankId::parse_str(bank_str)
        .ok_or_else(|| anyhow::anyhow!("unknown animation bank in key: {key}"))?;
    let id: usize = parts
        .next()
        .ok_or_else(|| anyhow::anyhow!("missing clip id in key: {key}"))?
        .parse()?;
    let range = match parts.next() {
        None => None,
        Some(span) => {
            let (s_str, e_str) = span
                .split_once('-')
                .ok_or_else(|| anyhow::anyhow!("invalid frame range in key: {key}"))?;
            Some((s_str.parse()?, e_str.parse()?))
        }
    };
    Ok((bank, id, range))
}

fn validate_slice_bounds(
    storage: &BankStorage,
    bank: AnimBankId,
    id: usize,
    raw_total_frames: u32,
    range: Option<(u32, u32)>,
) -> Result<(bool, u32, u32)> {
    let Some((s, e)) = range else {
        if bank != AnimBankId::Pack && raw_total_frames > 600 {
            bail!("locomotion bank {bank} requires explicit start/end slice bounds");
        }
        return Ok((false, 0, raw_total_frames));
    };
    if e <= s || e > raw_total_frames {
        bail!("invalid frame slice [{s}..{e}] for clip length {raw_total_frames}");
    }
    if bank != AnimBankId::Pack {
        if e - s > 1800 {
            bail!("locomotion slice length {} exceeds max 1800 frames", e - s);
        }
        let voids = storage.void_ranges_by_take.get(id).map(Vec::as_slice).unwrap_or(&[]);
        if ranges_overlap(voids, s, e) {
            bail!("locomotion slice [{s}..{e}] overlaps pruned dead void");
        }
        let runs = storage.amd_runs_by_take.get(id).map(Vec::as_slice).unwrap_or(&[]);
        if !runs.is_empty() && !runs.iter().any(|r| s >= r.s && e <= r.e) {
            bail!("locomotion slice [{s}..{e}] lies outside validated .amd intervals");
        }
    }
    Ok((true, s, e))
}

fn decode_contacts(
    buf: &[u8],
    rec_start: usize,
    track88: Option<&TrackEntry>,
    hashes: &HashMap<u32, String>,
    slice: Option<(u32, u32)>,
) -> Vec<AnimContactEvent> {
    let mut contacts = Vec::new();
    let Some(t88) = track88.and_then(|t| decode_track(buf, rec_start, t)) else {
        return contacts;
    };
    let (Some(frames_arr), Some(act_arr), Some(hash_arr)) = (
        t88.first().and_then(|c| c.as_uint()),
        t88.get(1).and_then(|c| c.as_uint()),
        t88.get(2).and_then(|c| c.as_uint()),
    ) else {
        return contacts;
    };
    let start_frame = slice.map(|(s, _)| s).unwrap_or(0);
    for k in 0..frames_arr.len().min(act_arr.len()).min(hash_arr.len()) {
        let f = frames_arr[k];
        if let Some((s, e)) = slice {
            if f < s || f >= e {
                continue;
            }
        }
        let aid = act_arr[k];
        let hash = hash_arr[k];
        contacts.push(AnimContactEvent {
            frame: f.saturating_sub(start_frame),
            action_id: aid,
            action_name: action_enum_name(aid),
            node_hash: hash,
            node_name: hashes.get(&hash).cloned().unwrap_or_default(),
        });
    }
    contacts
}

impl AnimCatalog {
    /// Loads and indexes an FM27 `shared/data/sianim` directory read-only with graceful degradation.
    pub fn load_from_sianim_dir(sianim_dir: &Path) -> Self {
        let vanilla_schemas = load_vanilla_schemas(Some(sianim_dir));
        if !sianim_dir.is_dir() {
            return Self::empty(sianim_dir, CatalogLoadStatus::MissingDir, vanilla_schemas);
        }
        let (male_skeleton, female_skeleton, node_hash_to_name) = load_skeletons_and_hashes(sianim_dir);
        let anim_dir = sianim_dir.join("animations");
        let mut banks = BTreeMap::new();
        let mut clips = Vec::new();
        let (mut pack_count, mut hidden_count) = (0usize, 0usize);
        let mut base_pools = BasePoolSizes::default();
        let status = match fs::read(anim_dir.join("pack.cat"))
            .ok()
            .and_then(|b| index_pack_bank(b, &node_hash_to_name, &mut clips, &mut base_pools).ok())
        {
            Some((storage, pc, hc)) => {
                banks.insert(AnimBankId::Pack, storage);
                pack_count = pc;
                hidden_count = hc;
                CatalogLoadStatus::Loaded
            }
            None => CatalogLoadStatus::MissingPackCat,
        };
        let mut locomotion_count = 0usize;
        let mut featured_flags = [false; 3];
        for spec in &LOCO_SPECS {
            if let Some((storage, cnt)) = index_loco_bank(&anim_dir, spec, &mut clips, &mut featured_flags) {
                banks.insert(spec.bank, storage);
                locomotion_count += cnt;
            }
        }
        let categories = summarize_categories(&clips);
        let clip_idx_by_key = clips.iter().enumerate().map(|(idx, c)| (c.key.clone(), idx)).collect();
        Self {
            inner: CatalogInner {
                sianim_dir: sianim_dir.to_path_buf(), status, banks, node_hash_to_name,
                male_skeleton, female_skeleton, vanilla_schemas, clips, clip_idx_by_key,
                categories, pack_count, base_pools, locomotion_count, hidden_count,
            },
        }
    }

    fn empty(sianim_dir: &Path, status: CatalogLoadStatus, vanilla_schemas: BTreeMap<u32, SchemaDef>) -> Self {
        Self {
            inner: CatalogInner {
                sianim_dir: sianim_dir.to_path_buf(), status, banks: BTreeMap::new(),
                node_hash_to_name: HashMap::new(), male_skeleton: None, female_skeleton: None,
                vanilla_schemas, clips: Vec::new(), clip_idx_by_key: HashMap::new(),
                categories: summarize_categories(&[]), pack_count: 0, locomotion_count: 0, hidden_count: 0,
                base_pools: BasePoolSizes::default(),
            },
        }
    }

    /// Load diagnostic status (`Loaded`, `MissingDir`, or `MissingPackCat`).
    pub fn status(&self) -> CatalogLoadStatus {
        self.inner.status
    }

    /// Root `sianim` directory used to load this catalog.
    pub fn sianim_dir(&self) -> &Path {
        &self.inner.sianim_dir
    }

    /// All indexed clips across `pack.cat` and locomotion banks.
    pub fn clips(&self) -> &[AnimClipMeta] {
        &self.inner.clips
    }

    /// Per-category clip counts in UI display order.
    pub fn categories(&self) -> &[AnimCategorySummary] {
        &self.inner.categories
    }

    /// Looks up clip metadata by canonical key (`"pack:5098"` or `"loco_male:0:120-360"`).
    pub fn clip_meta(&self, key: &str) -> Option<&AnimClipMeta> {
        self.inner.clip_idx_by_key.get(key).map(|&idx| &self.inner.clips[idx])
    }

    pub(crate) fn base_pool_sizes(&self) -> BasePoolSizes { self.inner.base_pools }

    /// Number of indexed `pack.cat` clips.
    pub fn pack_count(&self) -> usize {
        self.inner.pack_count
    }

    /// Number of indexed locomotion showcase windows.
    pub fn locomotion_count(&self) -> usize {
        self.inner.locomotion_count
    }

    /// Number of hidden/disabled clips indexed in `pack.cat`.
    pub fn hidden_count(&self) -> usize {
        self.inner.hidden_count
    }

    /// Returns the loaded male or female 86-bone skeleton (falling back to male if female is absent).
    pub fn skeleton(&self, gender: AnimGender) -> Option<&SkeletonData> {
        if gender.is_female() {
            self.inner.female_skeleton.as_ref().or(self.inner.male_skeleton.as_ref())
        } else {
            self.inner.male_skeleton.as_ref().or(self.inner.female_skeleton.as_ref())
        }
    }

    /// Vanilla `kick_skill_{basic,flair,rare}.json` schemas (disk or built-in `27.2.0` fallback).
    pub fn vanilla_schemas(&self) -> &BTreeMap<u32, SchemaDef> {
        &self.inner.vanilla_schemas
    }

    /// Raw byte buffer for a loaded archive bank.
    pub fn bank_buf(&self, bank: AnimBankId) -> Option<&[u8]> {
        self.inner.banks.get(&bank).map(|b| b.buf.as_slice())
    }

    /// Record ranges for a loaded archive bank.
    pub fn bank_records(&self, bank: AnimBankId) -> Option<&[CatRecord]> {
        self.inner.banks.get(&bank).map(|b| b.records.as_slice())
    }

    /// Borrows the exact byte slice for record `id` inside `bank`.
    pub fn bank_record_slice(&self, bank: AnimBankId, id: usize) -> Option<&[u8]> {
        let storage = self.inner.banks.get(&bank)?;
        pack_record_slice(&storage.buf, *storage.records.get(id)?)
    }

    /// Borrows the exact byte slice for `pack.cat` record `clip_id`.
    pub fn pack_record_slice(&self, clip_id: usize) -> Option<&[u8]> {
        self.bank_record_slice(AnimBankId::Pack, clip_id)
    }

    /// Relative STAB path for `pack.cat` record `clip_id`.
    pub fn pack_clip_path(&self, clip_id: usize) -> Option<&str> {
        self.inner.banks.get(&AnimBankId::Pack).and_then(|b| b.names.get(clip_id)).map(String::as_str)
    }

    /// Validated `.amd` contiguous frame runs for one locomotion take.
    pub fn bank_amd_runs(&self, bank: AnimBankId, take_idx: usize) -> &[FrameRange] {
        self.inner.banks.get(&bank).and_then(|b| b.amd_runs_by_take.get(take_idx)).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Pruned dead-void frame ranges detected for one locomotion take.
    pub fn bank_void_ranges(&self, bank: AnimBankId, take_idx: usize) -> &[FrameRange] {
        self.inner.banks.get(&bank).and_then(|b| b.void_ranges_by_take.get(take_idx)).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Filters indexed clips using cross-script search folding, category, gender, bank, and hidden flag.
    pub fn search_and_filter(&self, filter: &AnimSearchFilter) -> Vec<&AnimClipMeta> {
        self.inner
            .clips
            .iter()
            .filter(|c| {
                let cat_ok = match filter.category {
                    Some(AnimCategoryId::Featured) => c.is_featured,
                    Some(cat) => c.category == cat,
                    None => true,
                };
                cat_ok
                    && filter.gender.is_none_or(|g| c.gender == g)
                    && filter.bank.is_none_or(|b| c.bank == b)
                    && (!filter.hidden_only || c.is_hidden || c.is_unlockable_hidden)
                    && matches_search_fold(&c.search_fold, &filter.query)
            })
            .collect()
    }

    /// Decodes a clip by canonical key (`"pack:5091"` or `"loco_male:0:120-360"`).
    pub fn decode_clip_by_key(&self, key: &str) -> Result<AnimClipData> {
        let (bank, id, range) = parse_clip_key(key)?;
        self.decode_clip(bank, id, range)
    }

    /// Decodes all 24 spline slots, `slot[88]` contacts, and `slot[91]` kinematics for a clip or slice.
    pub fn decode_clip(
        &self,
        bank: AnimBankId,
        id: usize,
        range: Option<(u32, u32)>,
    ) -> Result<AnimClipData> {
        let storage = self.inner.banks.get(&bank).ok_or_else(|| anyhow::anyhow!("unknown bank: {bank}"))?;
        let rec = *storage.records.get(id).ok_or_else(|| anyhow::anyhow!("invalid clip id {id} for {bank}"))?;
        let tracks = read_record_track_table(&storage.buf, rec.start, rec.end);
        let mut meta91 = parse_slot91_meta(&storage.buf, rec.start, tracks.get(91));
        let (is_sliced, start_frame, end_frame) = validate_slice_bounds(storage, bank, id, meta91.total_frames, range)?;
        let total_frames = end_frame.saturating_sub(start_frame).max(1);

        let mut decoded_tracks: BTreeMap<usize, DecodedTrack> = BTreeMap::new();
        for slot in DECODED_SPLINE_SLOTS {
            if let Some(sliced) = tracks
                .get(slot)
                .and_then(|tr| decode_track(&storage.buf, rec.start, tr))
                .and_then(|raw| slice_spline_track(slot, &raw, start_frame, end_frame, is_sliced))
            {
                decoded_tracks.insert(slot, sliced);
            }
        }
        let slice_opt = is_sliced.then_some((start_frame, end_frame));
        let contacts = decode_contacts(&storage.buf, rec.start, tracks.get(88), &self.inner.node_hash_to_name, slice_opt);

        let rel_path = storage.names.get(id).cloned().unwrap_or_else(|| format!("{}#take_{id}", bank.as_str()));
        if bank == AnimBankId::Pack {
            normalize_authored_out_dir(&rel_path, &mut meta91.ball);
        }
        let base_name = rel_path.rsplit('/').next().unwrap_or(&rel_path).to_string();
        let gender = if bank == AnimBankId::LocoFemale || rel_path.starts_with("female/") || meta91.gender_byte == 1 {
            AnimGender::Female
        } else if bank == AnimBankId::LocoOfficial || rel_path.contains("referee") || rel_path.contains("linesman") {
            AnimGender::Official
        } else {
            AnimGender::Male
        };
        let rig_gender = if bank == AnimBankId::Pack {
            if meta91.gender_byte == 1 { AnimGender::Female } else { AnimGender::Male }
        } else if bank == AnimBankId::LocoFemale {
            AnimGender::Female
        } else {
            AnimGender::Male
        };
        let key = if is_sliced {
            format!("{}:{id}:{start_frame}-{end_frame}", bank.as_str())
        } else {
            format!("{}:{id}", bank.as_str())
        };
        Ok(AnimClipData {
            key, id, bank, name: base_name, path: rel_path, gender, rig_gender,
            total_frames, start_frame, end_frame, fps: 60, tracks: decoded_tracks, contacts, ball: meta91.ball,
        })
    }
}
