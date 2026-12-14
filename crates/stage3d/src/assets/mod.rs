//! Read-only pure-Rust FM27 local UnityFS 3D character, football, and turf asset extractor.

mod bcn;
mod cache;
mod extract;
mod extract_media;
mod mesh;
mod serialized;
mod skeleton;
mod types;
mod unity_value;
mod unityfs;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_bounds;

pub use types::*;

use anyhow::Result;
use std::path::Path;

/// Loads cached FM27 3D assets or extracts them read-only from `<fm27_dir>/fm_Data/...`.
pub fn load_or_extract_fm27_assets(fm27_dir: &Path) -> Result<Fm27Assets3d> {
    let candidate = fm27_dir.join(FM27_AA_REL_PATH);
    let aa_dir = if candidate.is_dir() {
        candidate
    } else if fm27_dir.join(extract::REQUIRED_BUNDLES[0]).is_file() {
        fm27_dir.to_path_buf()
    } else {
        candidate
    };
    let stamps = cache::collect_bundle_stamps(&aa_dir)?;
    let cache_path = cache::default_cache_path();
    if let Some(cached) = cache::load_assets_cache(&cache_path, &stamps)? {
        return Ok(cached);
    }
    let (assets, diag) = extract::extract_fm27_assets(&aa_dir)?;
    anyhow::ensure!(
        diag.male_ibm_checked > 0
            && diag.female_ibm_checked > 0
            && diag.male_ibm_max_err < 1e-3
            && diag.female_ibm_max_err < 1e-3,
        "FM27 skeleton IBM mismatch (male {:.2e}/{}, female {:.2e}/{})",
        diag.male_ibm_max_err,
        diag.male_ibm_checked,
        diag.female_ibm_max_err,
        diag.female_ibm_checked
    );
    let _ = cache::save_assets_cache(&cache_path, &stamps, &assets);
    Ok(assets)
}
