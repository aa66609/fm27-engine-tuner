use crate::deploy_text::{DeployText, text};
use crate::export_gate::{ExportKind, check_export_target};
pub use crate::hero_bundle::FILE_NATIVE_DLL;
use crate::hero_bundle::{REL_HEROES_IMPORT, ZipHeroes, zip_heroes};
pub use crate::zip_atomic::PackageSummary;
use crate::zip_atomic::{ZipEntry, write_zip_atomically};
use anyhow::{Context, Result, bail};
use fm27_tuner_core::{Lang, read_snapshot};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

include!(concat!(env!("OUT_DIR"), "/bundled_plugin.rs"));

pub const RELEASE_SCRIPT: &str = if cfg!(target_os = "macos") {
    "scripts/build-release-macos.sh"
} else {
    "scripts/build-release.ps1"
};
pub const PLUGIN_DIR_NAME: &str = "FM27EngineTuner";
pub const FILE_CSHARP_DLL: &str = "FM27EngineTuner.dll";
pub const FILE_PANEL_DLL: &str = "FM27EngineTuner.Panel.dll";
pub const FILE_LEVERS_CFG: &str = "levers.cfg";
#[allow(dead_code)]
pub const FILE_LOG_NAME: &str = "FM27EngineTuner.log";

pub const REL_CSHARP_DLL: &str = "BepInEx/plugins/FM27EngineTuner/FM27EngineTuner.dll";
pub const REL_PANEL_DLL: &str = "BepInEx/plugins/FM27EngineTuner/FM27EngineTuner.Panel.dll";
#[cfg(target_os = "macos")]
pub const REL_NATIVE_DLL: &str = "BepInEx/plugins/FM27EngineTuner/libfm27_engine_hook.dylib";
#[cfg(target_os = "windows")]
pub const REL_NATIVE_DLL: &str = "BepInEx/plugins/FM27EngineTuner/fm27_engine_hook.dll";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub const REL_NATIVE_DLL: &str = "BepInEx/plugins/FM27EngineTuner/libfm27_engine_hook.so";
pub const REL_LEVERS_CFG: &str = "BepInEx/plugins/FM27EngineTuner/levers.cfg";
pub const REL_README_MD: &str = "README.md";
pub const REL_LICENSE: &str = "LICENSE";

/// The macOS launcher may exist before BepInEx creates its own directory.
pub fn bepinex_root_for(game_dir: &Path, is_macos: bool) -> PathBuf {
    if is_macos {
        let launcher = game_dir.join("FM27-BepInEx");
        let nested = launcher.join("BepInEx");
        if nested.is_dir() || launcher.is_dir() {
            return nested;
        }
    }
    game_dir.join("BepInEx")
}

pub fn bepinex_root(game_dir: &Path) -> PathBuf {
    bepinex_root_for(game_dir, cfg!(target_os = "macos"))
}

pub fn display_plugin_rel_dir(plugin_dir: &Path) -> &'static str {
    if plugin_dir.iter().any(|part| part == "FM27-BepInEx") {
        "FM27-BepInEx/BepInEx/plugins/FM27EngineTuner/"
    } else {
        "BepInEx/plugins/FM27EngineTuner/"
    }
}

fn mod_asset_path(root: &Path, rel: &str) -> PathBuf {
    match rel.strip_prefix("BepInEx/") {
        Some(path) => bepinex_root(root).join(path),
        None => root.join(rel),
    }
}

/// Returns `true` when both self-owned plugin DLLs were embedded at build time
/// (`--features bundle-plugin` or staged in `target/plugin-stage/`).
pub fn has_bundled_plugin() -> bool {
    BUNDLED_PLUGIN_DLL.is_some() && BUNDLED_HOOK_DLL.is_some()
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModAssetOrigin {
    /// Self-contained inside `fm27-engine-tuner.exe` (when plugin DLLs are bundled at build time).
    Embedded,
    /// Optional external mod root on disk containing `BepInEx/plugins/FM27EngineTuner/*.dll`.
    External(PathBuf),
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct BundleFileStatus {
    pub rel_path: &'static str,
    pub required: bool,
    pub exists: bool,
    pub embedded: bool,
    pub bytes: u64,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ModSourceStatus {
    pub origin: ModAssetOrigin,
    pub files: Vec<BundleFileStatus>,
}

#[allow(dead_code)]
impl ModSourceStatus {
    /// Default status backed by workspace docs and (when bundled) self-owned plugin DLLs.
    pub fn embedded(current_cfg_bytes: usize) -> Self {
        let plugin_len = BUNDLED_PLUGIN_DLL.map(|b| b.len() as u64).unwrap_or(0);
        let panel_len = BUNDLED_PANEL_DLL.map(|b| b.len() as u64).unwrap_or(0);
        let hook_len = BUNDLED_HOOK_DLL.map(|b| b.len() as u64).unwrap_or(0);
        let row = |rel_path, required, exists, embedded, bytes| BundleFileStatus {
            rel_path, required, exists, embedded, bytes,
        };
        Self {
            origin: ModAssetOrigin::Embedded,
            files: vec![
                row(REL_CSHARP_DLL, true, BUNDLED_PLUGIN_DLL.is_some(), BUNDLED_PLUGIN_DLL.is_some(), plugin_len),
                row(REL_PANEL_DLL, false, BUNDLED_PANEL_DLL.is_some(), BUNDLED_PANEL_DLL.is_some(), panel_len),
                row(REL_NATIVE_DLL, true, BUNDLED_HOOK_DLL.is_some(), BUNDLED_HOOK_DLL.is_some(), hook_len),
                row(REL_LEVERS_CFG, false, true, true, current_cfg_bytes as u64),
                row(REL_README_MD, false, true, true, BUNDLED_README_MD.len() as u64),
                row(REL_LICENSE, false, true, true, BUNDLED_LICENSE_TXT.len() as u64),
            ],
        }
    }

    pub fn is_embedded(&self) -> bool {
        matches!(self.origin, ModAssetOrigin::Embedded)
    }

    pub fn has_plugin_dlls(&self) -> bool {
        match &self.origin {
            ModAssetOrigin::Embedded => has_bundled_plugin(),
            ModAssetOrigin::External(root) => is_valid_mod_root(root),
        }
    }

    pub fn has_panel_dll(&self) -> bool {
        match &self.origin {
            ModAssetOrigin::Embedded => BUNDLED_PANEL_DLL.is_some_and(|b| !b.is_empty()),
            ModAssetOrigin::External(root) => {
                fs::metadata(mod_asset_path(root, REL_PANEL_DLL)).is_ok_and(|m| m.is_file() && m.len() > 0)
            }
        }
    }

    pub fn external_root(&self) -> Option<&Path> {
        match &self.origin {
            ModAssetOrigin::Embedded => None,
            ModAssetOrigin::External(p) => Some(p.as_path()),
        }
    }

    pub fn levers_path(&self) -> Option<PathBuf> {
        self.plugin_dir().map(|dir| dir.join(FILE_LEVERS_CFG))
    }

    pub fn plugin_dir(&self) -> Option<PathBuf> {
        self.external_root().map(|r| bepinex_root(r).join("plugins").join(PLUGIN_DIR_NAME))
    }
}

#[allow(dead_code)]
pub fn is_valid_mod_root(dir: &Path) -> bool {
    let plugin = bepinex_root(dir).join("plugins").join(PLUGIN_DIR_NAME);
    plugin.join(FILE_CSHARP_DLL).is_file() && plugin.join(FILE_NATIVE_DLL).is_file()
}

/// Normalizes a user-chosen path (mod root, `BepInEx`, or `FM27EngineTuner` plugin folder) to the mod root.
#[allow(dead_code)]
pub fn normalize_mod_root(selected: &Path) -> Option<PathBuf> {
    if is_valid_mod_root(selected) { return Some(selected.to_path_buf()); }
    if let Some(parent) = selected.parent() && is_valid_mod_root(parent) { return Some(parent.to_path_buf()); }
    if selected.join(FILE_CSHARP_DLL).is_file() && selected.join(FILE_NATIVE_DLL).is_file()
        && let Some(root) = selected.parent().and_then(Path::parent).and_then(Path::parent)
        && is_valid_mod_root(root)
    {
        return Some(root.to_path_buf());
    }
    None
}

#[allow(dead_code)]
pub fn inspect_external_mod_source(mod_root: &Path) -> ModSourceStatus {
    let entries: &[(&'static str, bool)] = &[
        (REL_CSHARP_DLL, true), (REL_PANEL_DLL, false), (REL_NATIVE_DLL, true),
        (REL_LEVERS_CFG, false), (REL_README_MD, false), (REL_LICENSE, false),
    ];
    let files = entries.iter().map(|&(rel_path, required)| {
        let full = mod_asset_path(mod_root, rel_path);
        match fs::metadata(&full) {
            Ok(meta) if meta.is_file() => BundleFileStatus { rel_path, required, exists: true, embedded: false, bytes: meta.len() },
            _ => BundleFileStatus { rel_path, required, exists: false, embedded: false, bytes: 0 },
        }
    }).collect();
    ModSourceStatus { origin: ModAssetOrigin::External(mod_root.to_path_buf()), files }
}

/// Reads an asset payload from either the embedded binary or an optional external mod folder.
fn load_asset_bytes(origin: &ModAssetOrigin, rel: &str) -> Result<Option<Vec<u8>>> {
    match origin {
        ModAssetOrigin::Embedded => {
            let slice: Option<&[u8]> = match rel {
                REL_CSHARP_DLL => BUNDLED_PLUGIN_DLL,
                REL_PANEL_DLL => BUNDLED_PANEL_DLL,
                REL_NATIVE_DLL => BUNDLED_HOOK_DLL,
                REL_README_MD => Some(BUNDLED_README_MD),
                REL_LICENSE => Some(BUNDLED_LICENSE_TXT),
                _ => None,
            };
            Ok(slice.map(|s| s.to_vec()))
        }
        ModAssetOrigin::External(mod_root) => {
            let src = mod_asset_path(mod_root, rel);
            if !src.is_file() {
                if rel == REL_README_MD {
                    return Ok(Some(BUNDLED_README_MD.to_vec()));
                }
                if rel == REL_LICENSE {
                    return Ok(Some(BUNDLED_LICENSE_TXT.to_vec()));
                }
                return Ok(None);
            }
            let mut buf = Vec::new();
            File::open(&src)
                .with_context(|| format!("Failed to read {}", src.display()))?
                .read_to_end(&mut buf)?;
            Ok(Some(buf))
        }
    }
}

pub fn export_share_json(path: &Path, json: &str, lang: Lang) -> Result<()> {
    check_export_target(path, ExportKind::Share, lang)?;
    if crate::levers_file::is_levers_cfg_path(path) {
        bail!("{}", crate::levers_file::share_json_levers_target_message(lang));
    }
    fs::write(path, json).map_err(|e| anyhow::Error::msg(match lang {
        Lang::ZhTw => format!("寫入失敗：{e}"),
        Lang::ZhCn => format!("写入失败：{e}"),
        Lang::En => format!("Write failed: {e}"),
        Lang::Ko => format!("저장 실패: {e}"),
        Lang::Ja => format!("書き込み失敗：{e}"),
    }))
}

pub fn export_levers_to_path_lang(target_path: &Path, cfg_text: &str, lang: Lang) -> Result<PathBuf> {
    crate::levers_file::publish_levers_protected(target_path, cfg_text, lang)
}

/// Saves `levers.cfg` via staged sibling rename, refusing to overwrite an invalid `levers.cfg`.
pub fn export_levers_to_path(target_path: &Path, cfg_text: &str) -> Result<PathBuf> {
    export_levers_to_path_lang(target_path, cfg_text, Lang::En)
}

/// Saves `levers.cfg` directly into an external mod root via staged sibling rename,
/// refusing to overwrite an invalid `levers.cfg`.
#[allow(dead_code)]
pub fn save_levers_in_place(mod_root: &Path, cfg_text: &str) -> Result<PathBuf> {
    let plugin_dir = bepinex_root(mod_root).join("plugins").join(PLUGIN_DIR_NAME);
    fs::create_dir_all(&plugin_dir)
        .with_context(|| format!("Failed to create directory {}", plugin_dir.display()))?;

    let target = plugin_dir.join(FILE_LEVERS_CFG);
    export_levers_to_path(&target, cfg_text)
}

fn static_sianim_zip_path(path: &str) -> Result<&'static str> {
    match path {
        "sianim_patches/schemas/kick_skill_basic.json" => Ok("sianim_patches/schemas/kick_skill_basic.json"),
        "sianim_patches/schemas/kick_skill_flair.json" => Ok("sianim_patches/schemas/kick_skill_flair.json"),
        "sianim_patches/schemas/kick_skill_rare.json" => Ok("sianim_patches/schemas/kick_skill_rare.json"),
        "sianim_patches/pack_patch_manifest.json" => Ok("sianim_patches/pack_patch_manifest.json"),
        "sianim_patches/apply_sianim_patches.ps1" => Ok("sianim_patches/apply_sianim_patches.ps1"),
        "sianim_patches/revert_sianim_patches.ps1" => Ok("sianim_patches/revert_sianim_patches.ps1"),
        other => bail!("Unexpected sianim ZIP entry path: {other}"),
    }
}

/// Packages the complete installable Mod `.zip`, appending `sianim_patches/` when
/// `sianim_patch` has active schema overrides or hidden-clip selections.
pub fn package_mod_zip_with_sianim(
    origin: &ModAssetOrigin,
    cfg_text: &str,
    output_zip_path: &Path,
    heroes_path: Option<&Path>,
    sianim_patch: Option<&fm27_sandbox::patch::SianimPatchConfig>,
    lang: Lang,
) -> Result<(PackageSummary, ZipHeroes)> {
    let plugin = heroes_path.and_then(Path::parent);
    check_export_target(output_zip_path, ExportKind::Zip(plugin), lang)?;
    let heroes = zip_heroes(heroes_path.map(|p| read_snapshot(p, lang)));
    let mut entries = Vec::new();
    for rel in [REL_CSHARP_DLL, REL_NATIVE_DLL] {
        let Some(buf) = load_asset_bytes(origin, rel)? else {
            bail!(
                "Missing required plugin binary `{rel}`. Build with `--features bundle-plugin` (or run {RELEASE_SCRIPT}) to bundle the FM27EngineTuner plugin DLLs."
            );
        };
        if buf.is_empty() {
            bail!("Plugin binary `{rel}` is empty");
        }
        entries.push(ZipEntry { path: rel, bytes: buf });
    }
    if let Some(panel_buf) = load_asset_bytes(origin, REL_PANEL_DLL)? {
        if !panel_buf.is_empty() {
            entries.push(ZipEntry { path: REL_PANEL_DLL, bytes: panel_buf });
        }
    }
    entries.push(ZipEntry { path: REL_LEVERS_CFG, bytes: cfg_text.as_bytes().to_vec() });
    for rel in [REL_README_MD, REL_LICENSE] {
        if let Some(bytes) = load_asset_bytes(origin, rel)? {
            entries.push(ZipEntry { path: rel, bytes });
        }
    }
    let comment = if let ZipHeroes::Include(copy) = &heroes {
        entries.push(ZipEntry { path: REL_HEROES_IMPORT, bytes: copy.as_bytes().to_vec() });
        Some(text(DeployText::ZipHeroesImportNote, lang))
    } else {
        None
    };
    if let Some(patch_cfg) = sianim_patch
        && patch_cfg.has_any_changes()
    {
        for (rel_name, bytes) in fm27_sandbox::patch::build_zip_sianim_entries(patch_cfg, None) {
            entries.push(ZipEntry {
                path: static_sianim_zip_path(&rel_name)?,
                bytes,
            });
        }
    }
    let summary = write_zip_atomically(output_zip_path, &entries, comment)?;
    Ok((summary, heroes))
}

#[derive(Debug, Clone)]
pub struct DeployOutcome {
    pub plugin_dir: PathBuf,
    pub has_bepinex_core: bool,
    #[cfg_attr(not(test), allow(dead_code))]
    pub wrote_dlls: bool,
    pub skipped_locked_dlls: bool,
    pub dll_disposition: crate::deploy_commit::DllDisposition,
    pub plugin_installed: bool,
    /// Features `levers.cfg` needs that the target native hook (checked before writing)
    /// does not export. When non-empty, neither DLLs nor `levers.cfg` are written.
    pub hook_missing_features: Vec<HookFeature>,
    /// Populated only when the user explicitly opted in to applying `shared/data/sianim/` patches.
    pub sianim_applied: Option<fm27_sandbox::patch::ApplyReport>,
}

/// A `levers.cfg` capability that only newer hook DLLs parse. A hook that does not know a
/// directive rejects the whole file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookFeature {
    /// `scope` (v2.2.0 hook and later).
    MatchScope,
    /// `star_flair_mode` / `star_flair_tier` (v2.3.0 hook and later).
    StarFlair,
}

impl HookFeature {
    /// Exports that mark a hook build which parses this feature's directives.
    pub fn required_exports(self) -> &'static [&'static str] {
        match self {
            Self::MatchScope => &["fm27_hook_players_skipped_scope"],
            Self::StarFlair => &["fm27_hook_star_players_gated", "fm27_hook_live_flair_boosts"],
        }
    }
}

/// Features the directives in `cfg_text` need, read from the text itself (so a Star mode `off`
/// with custom `star_flair_tier` lines still counts: the lines are in the file).
pub fn required_hook_features(cfg_text: &str) -> Vec<HookFeature> {
    let (mut scope, mut star) = (false, false);
    for line in cfg_text.lines() {
        let code = line.trim_start_matches('\u{feff}').split('#').next().unwrap_or("");
        match code.split_whitespace().next() {
            Some("scope") => scope = true,
            Some(t) if t.starts_with("star_flair_") => star = true,
            _ => {}
        }
    }
    let mut out = Vec::new();
    if scope {
        out.push(HookFeature::MatchScope);
    }
    if star {
        out.push(HookFeature::StarFlair);
    }
    out
}

/// The features in `required` that the hook image `hook_bytes` does not export. An image whose
/// export table cannot be read lacks all of them.
pub fn missing_hook_features(hook_bytes: &[u8], required: &[HookFeature]) -> Vec<HookFeature> {
    let exports = crate::pe_exports::hook_export_names(hook_bytes).unwrap_or_default();
    required
        .iter()
        .copied()
        .filter(|f| !f.required_exports().iter().all(|e| exports.iter().any(|x| x == e)))
        .collect()
}

/// Features `cfg_text` needs that the native hook next to `target_cfg_path` lacks.
/// Empty when no hook sits next to it (nothing there would reject the file).
pub fn target_dir_missing_hook_features(target_cfg_path: &Path, cfg_text: &str) -> Vec<HookFeature> {
    let required = required_hook_features(cfg_text);
    if required.is_empty() {
        return required;
    }
    let Some(sibling_hook) = target_cfg_path.parent().map(|p| p.join(FILE_NATIVE_DLL)) else {
        return Vec::new();
    };
    if !sibling_hook.is_file() {
        return Vec::new();
    }
    match fs::read(&sibling_hook) {
        Ok(bytes) => missing_hook_features(&bytes, &required),
        Err(_) => required,
    }
}

/// The macOS launcher loads BepInEx without the Windows Doorstop proxy.
pub fn has_bepinex_il2cpp(dir: &Path) -> bool {
    (cfg!(target_os = "macos") || dir.join("winhttp.dll").is_file())
        && bepinex_root(dir).join("core/BepInEx.Unity.IL2CPP.dll").is_file()
}

/// Deploys the loader, platform hook and custom `levers.cfg` into the BepInEx plugin folder.
///
/// - Skips overwriting DLLs whose on-disk bytes already match, allowing safe match-to-match
///   `levers.cfg` hot-reload even while FM27 holds the DLLs loaded in memory.
/// - If an existing DLL is locked/read-only (e.g., FM27 running with an older DLL), sets
///   `skipped_locked_dlls = true` and `wrote_dlls = false` while still updating `levers.cfg`.
/// - Updates an existing valid `levers.cfg` via staged sibling rename without backups; refuses to
///   overwrite an invalid or unreadable `levers.cfg` and propagates rename failures without copying.
/// - In source-only unbundled builds (where plugin DLLs were not embedded), writes `levers.cfg`
///   cleanly and reports `wrote_dlls = false` so the UI can surface a clear localized hint.
#[cfg_attr(not(test), allow(dead_code))]
pub fn deploy_to_fm27_folder(
    origin: &ModAssetOrigin,
    cfg_text: &str,
    fm27_game_dir: &Path,
) -> Result<DeployOutcome> {
    deploy_to_fm27_folder_lang(origin, cfg_text, fm27_game_dir, Lang::En)
}

pub fn deploy_to_fm27_folder_lang(
    origin: &ModAssetOrigin,
    cfg_text: &str,
    fm27_game_dir: &Path,
    lang: Lang,
) -> Result<DeployOutcome> {
    deploy_to_fm27_folder_with_sianim(origin, cfg_text, fm27_game_dir, None, lang)
}

/// Deploys BepInEx plugin + `levers.cfg`, and only when `opt_in_sianim` is explicitly `Some`
/// with active changes, applies `shared/data/sianim/` patches with verified vanilla backup.
pub fn deploy_to_fm27_folder_with_sianim(
    origin: &ModAssetOrigin,
    cfg_text: &str,
    fm27_game_dir: &Path,
    opt_in_sianim: Option<&fm27_sandbox::patch::SianimPatchConfig>,
    lang: Lang,
) -> Result<DeployOutcome> {
    use crate::deploy_commit::{
        CommitFault, DeployTarget, DllDisposition, DllRole, DllSpec, SianimOptIn,
        commit_coordinated_deploy, commit_opt_in_sianim,
    };
    let has_bepinex_core = has_bepinex_il2cpp(fm27_game_dir);
    if let Some(patch_cfg) = opt_in_sianim.filter(|cfg| cfg.has_any_changes()) {
        let status = fm27_sandbox::patch::inspect_sianim_disk_status(fm27_game_dir);
        let backup = fm27_sandbox::patch::inspect_backup_status(fm27_game_dir);
        if !crate::ws::is_sianim_preflight_ready(&status, &backup) {
            let _ = commit_opt_in_sianim(Some(SianimOptIn { fm27_game_dir, patch_cfg, lang }))?;
            bail!("sianim preflight failed before deploy commit");
        }
    }
    let dest_plugin_dir = bepinex_root(fm27_game_dir).join("plugins").join(PLUGIN_DIR_NAME);
    fs::create_dir_all(&dest_plugin_dir)
        .with_context(|| format!("Failed to create deploy directory {}", dest_plugin_dir.display()))?;
    let pair = match (load_asset_bytes(origin, REL_CSHARP_DLL)?, load_asset_bytes(origin, REL_NATIVE_DLL)?) {
        (Some(cs), Some(nat)) => Some((cs, nat)),
        (None, None) => None,
        _ => bail!("Incomplete supplied plugin DLL set; both loader and native hook DLLs are required"),
    };
    let panel_bytes = load_asset_bytes(origin, REL_PANEL_DLL)?.filter(|b| !b.is_empty());
    let specs = pair.as_ref().map(|(cs, nat)| {
        let mut list = vec![
            DllSpec { file_name: FILE_NATIVE_DLL, bytes: nat.as_slice(), role: DllRole::NativeHook },
            DllSpec { file_name: FILE_CSHARP_DLL, bytes: cs.as_slice(), role: DllRole::RequiredLoader },
        ];
        if let Some(panel) = panel_bytes.as_deref() {
            list.push(DllSpec { file_name: FILE_PANEL_DLL, bytes: panel, role: DllRole::OptionalAddon });
        }
        list
    });
    let dest_cfg = dest_plugin_dir.join(FILE_LEVERS_CFG);
    let required = required_hook_features(cfg_text);
    let target = DeployTarget { dest_dir: &dest_plugin_dir, dest_cfg: &dest_cfg, native_hook_name: FILE_NATIVE_DLL, cfg_text, lang };
    let committed = commit_coordinated_deploy(
        &target, specs.as_ref().map(Vec::as_slice), &required,
        |bytes| missing_hook_features(bytes, &required), CommitFault::None,
    )?;
    let sianim_applied = if committed.hook_missing_features.is_empty() {
        commit_opt_in_sianim(opt_in_sianim.map(|patch_cfg| SianimOptIn { fm27_game_dir, patch_cfg, lang }))?
    } else {
        None
    };
    let plugin_installed = dest_plugin_dir.join(FILE_CSHARP_DLL).is_file() && dest_plugin_dir.join(FILE_NATIVE_DLL).is_file();
    let skipped_locked_dlls = committed.disposition == DllDisposition::SkippedLocked;
    let wrote_dlls = committed.hook_missing_features.is_empty()
        && matches!(committed.disposition, DllDisposition::Updated | DllDisposition::Unchanged);
    Ok(DeployOutcome {
        plugin_dir: dest_plugin_dir, has_bepinex_core, wrote_dlls, skipped_locked_dlls,
        dll_disposition: committed.disposition, plugin_installed,
        hook_missing_features: committed.hook_missing_features, sianim_applied,
    })
}

/// Reveals a file or opens a directory in Explorer or Finder.
pub fn open_in_explorer(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        if path.is_file() {
            let _ = std::process::Command::new("explorer.exe")
                .arg(format!("/select,{}", path.display()))
                .spawn();
        } else {
            let _ = std::process::Command::new("explorer.exe")
                .arg(path)
                .spawn();
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut open = std::process::Command::new("open");
        if path.is_file() {
            open.arg("-R");
        }
        let _ = open.arg(path).spawn();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = path;
}


pub const FM27_STEAM_APP_ID: &str = "4530370";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fm27DetectSource {
    Steam,
    Epic,
    Xbox,
    DriveScan,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConflictKind {
    RealFootball,
    OtherLeversMod,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictingPlugin {
    pub kind: ConflictKind,
    pub rel_path: String,
    pub file_name: String,
}

#[derive(Debug, Clone)]
pub struct Fm27InstallInfo {
    pub path: PathBuf,
    pub source: Fm27DetectSource,
    pub has_bepinex: bool,
    pub has_mod_installed: bool,
    pub existing_levers: Option<PathBuf>,
    pub conflicting_plugins: Vec<ConflictingPlugin>,
}

/// Read-only scan of the plugins folder (up to directory depth 3, case-insensitive)
/// for known conflicting match-engine mods:
/// - RealFootball DLLs and dylibs -> [`ConflictKind::RealFootball`]
/// - Any `levers.cfg` outside `FM27EngineTuner/` -> [`ConflictKind::OtherLeversMod`]
///
/// Skips our own `FM27EngineTuner/` folder, symlinks, and `.disabled` / `.bak` entries.
pub fn scan_conflicting_plugins(plugins_dir: &Path) -> Vec<ConflictingPlugin> {
    const MAX_DIR_DEPTH: usize = 3;
    let mut found = Vec::new();
    if !plugins_dir.is_dir() {
        return found;
    }

    fn walk(
        root: &Path,
        dir: &Path,
        depth: usize,
        out: &mut Vec<ConflictingPlugin>,
    ) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let name_os = entry.file_name();
            let name = name_os.to_string_lossy();
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".disabled") || lower.ends_with(".bak") {
                continue;
            }
            let path = entry.path();
            if ft.is_dir() {
                if depth == 0 && lower == PLUGIN_DIR_NAME.to_ascii_lowercase() {
                    continue;
                }
                if depth < MAX_DIR_DEPTH {
                    walk(root, &path, depth + 1, out);
                }
            } else if ft.is_file() {
                let kind = if (lower.starts_with("realfootball") && lower.ends_with(".dll"))
                    || (lower.ends_with(".dylib")
                        && (lower.starts_with("realfootball") || lower.starts_with("librealfootball")))
                {
                    Some(ConflictKind::RealFootball)
                } else if lower == FILE_LEVERS_CFG {
                    Some(ConflictKind::OtherLeversMod)
                } else {
                    None
                };
                if let Some(kind) = kind {
                    let rel = path
                        .strip_prefix(root)
                        .unwrap_or(&path)
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/");
                    out.push(ConflictingPlugin {
                        kind,
                        rel_path: rel,
                        file_name: name.into_owned(),
                    });
                }
            }
        }
    }

    walk(plugins_dir, plugins_dir, 0, &mut found);
    found.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| a.rel_path.to_ascii_lowercase().cmp(&b.rel_path.to_ascii_lowercase()))
    });
    found
}

/// Validates that `dir` is an actual Football Manager 27 installation (excluding FM26/older versions
/// and Pre-Game Editor folders).
pub fn is_valid_fm27_dir(dir: &Path) -> bool {
    is_valid_fm27_dir_for(dir, cfg!(target_os = "macos"))
}

pub fn is_valid_fm27_dir_for(dir: &Path, is_macos: bool) -> bool {
    if !dir.is_dir() {
        return false;
    }
    if let Some(name) = dir.file_name().and_then(|n| n.to_str()) {
        let lower_name = name.to_ascii_lowercase();
        if lower_name.contains("editor") {
            return false;
        }
    }
    let has_game_files = if is_macos {
        dir.join("fm.app").is_dir()
    } else {
        dir.join("fm.exe").is_file()
            || (dir.join("GameAssembly.dll").is_file() && dir.join("fm_Data").is_dir())
    };
    if !has_game_files {
        return false;
    }

    let mut identified = false;
    for path in ["fm_Data/app.info", "fm.app/Contents/Resources/Data/app.info"] {
        let app_info = dir.join(path);
        if app_info.is_file() {
            let Ok(text) = fs::read_to_string(app_info) else { return false };
            let lower = text.to_ascii_lowercase();
            if lower.contains("editor")
                || !(lower.contains("football manager 27") || lower.contains("football manager 2027"))
            {
                return false;
            }
            identified = true;
        }
    }
    if identified {
        return true;
    }

    if let Some(name) = dir.file_name().and_then(|n| n.to_str()) {
        let lower_name = name.to_ascii_lowercase();
        if (lower_name.contains("football manager") || lower_name.contains("footballmanager"))
            && !lower_name.contains("27")
            && lower_name.chars().any(|c| c.is_ascii_digit())
        {
            return false;
        }
    }
    true
}

/// If the user manually picks a subfolder inside FM27 (like `BepInEx/` or `FM27EngineTuner/`),
/// walks up to the game root containing `fm.exe` or `fm.app`.
pub fn normalize_fm27_dir(selected: &Path) -> PathBuf {
    let mut cur = Some(selected);
    for _ in 0..5 {
        if let Some(d) = cur {
            if is_valid_fm27_dir(d) {
                return d.to_path_buf();
            }
            cur = d.parent();
        }
    }
    selected.to_path_buf()
}

/// Inspects an FM27 directory for BepInEx 6 (IL2CPP) and `FM27EngineTuner` install state.
pub fn inspect_fm27_dir(dir: &Path, source: Fm27DetectSource) -> Fm27InstallInfo {
    let has_bepinex = has_bepinex_il2cpp(dir);
    let plugins_root = bepinex_root(dir).join("plugins");
    let plugin_dir = plugins_root.join(PLUGIN_DIR_NAME);
    let has_mod_installed =
        plugin_dir.join(FILE_CSHARP_DLL).is_file() && plugin_dir.join(FILE_NATIVE_DLL).is_file();
    let cfg = plugin_dir.join(FILE_LEVERS_CFG);
    let existing_levers = if cfg.is_file() { Some(cfg) } else { None };
    let conflicting_plugins = scan_conflicting_plugins(&plugins_root);
    Fm27InstallInfo {
        path: dir.to_path_buf(),
        source,
        has_bepinex,
        has_mod_installed,
        existing_levers,
        conflicting_plugins,
    }
}

/// Extracts quoted `"key" "value"` pairs from Valve VDF / ACF text (unescaping `\\` -> `\`).
fn parse_vdf_values(text: &str, target_key: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut quoted = Vec::new();
        let mut chars = line.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '"' {
                let mut buf = String::new();
                while let Some(c) = chars.next() {
                    if c == '\\' {
                        if let Some(esc) = chars.next() {
                            buf.push(esc);
                        }
                    } else if c == '"' {
                        break;
                    } else {
                        buf.push(c);
                    }
                }
                quoted.push(buf);
            }
        }
        if quoted.len() >= 2 && quoted[0].eq_ignore_ascii_case(target_key) {
            out.push(quoted[1].clone());
        }
    }
    out
}

/// Minimal JSON string value extractor for Epic Games `.item` manifest files (zero extra deps).
#[cfg(any(target_os = "windows", test))]
fn parse_json_string_field(text: &str, field: &str) -> Option<String> {
    let needle = format!("\"{field}\"");
    let idx = text.find(&needle)?;
    let rest = &text[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = after[1..].chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(esc) = chars.next() {
                match esc {
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    '"' => out.push('"'),
                    other => out.push(other),
                }
            }
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

#[cfg(target_os = "windows")]
mod win_reg {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    pub const HKEY_CURRENT_USER: isize = -2147483647_i32 as isize;
    pub const HKEY_LOCAL_MACHINE: isize = -2147483646_i32 as isize;
    const RRF_RT_REG_SZ: u32 = 0x0000_0002;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            hkey: isize,
            lp_sub_key: *const u16,
            lp_value: *const u16,
            dw_flags: u32,
            pdw_type: *mut u32,
            pv_data: *mut u8,
            pcb_data: *mut u32,
        ) -> i32;
    }

    fn to_wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn read_reg_sz(root: isize, subkey: &str, value_name: &str) -> Option<String> {
        let sub_w = to_wide(subkey);
        let val_w = to_wide(value_name);
        let mut size_bytes: u32 = 0;
        let status = unsafe {
            RegGetValueW(
                root,
                sub_w.as_ptr(),
                val_w.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut size_bytes,
            )
        };
        if status != 0 || size_bytes < 2 {
            return None;
        }
        let mut buf: Vec<u16> = vec![0u16; (size_bytes as usize + 1) / 2];
        let mut out_bytes = (buf.len() * 2) as u32;
        let status2 = unsafe {
            RegGetValueW(
                root,
                sub_w.as_ptr(),
                val_w.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut u8,
                &mut out_bytes,
            )
        };
        if status2 != 0 {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        OsString::from_wide(&buf[..len]).into_string().ok()
    }
}

#[cfg(target_os = "windows")]
fn steam_roots_from_registry() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let queries = [
        (win_reg::HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
        (
            win_reg::HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
        ),
        (
            win_reg::HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Valve\Steam",
            "InstallPath",
        ),
    ];
    for (hive, subkey, val) in queries {
        if let Some(raw) = win_reg::read_reg_sz(hive, subkey, val) {
            let p = PathBuf::from(raw.replace('/', "\\"));
            if p.is_dir() && !roots.iter().any(|r: &PathBuf| r.eq_ignore_ascii_case_path(&p)) {
                roots.push(p);
            }
        }
    }
    roots
}

trait PathEqCi {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool;
}

impl PathEqCi for PathBuf {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool {
        self.to_string_lossy()
            .eq_ignore_ascii_case(&other.to_string_lossy())
    }
}

/// Automatically detects the Football Manager 27 installation folder across:
/// 1. Steam Registry (`InstallLocation` for App 4530370 + `libraryfolders.vdf` + `appmanifest_4530370.acf`)
/// 2. Epic Games Launcher manifests (`C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests\*.item`)
/// 3. Xbox / PC Game Pass (`<Drive>:\XboxGames\Football Manager 27\Content`)
/// 4. Common library directories across mounted drive letters (`C..=Z`)
pub fn discover_fm27_install() -> Option<Fm27InstallInfo> {
    #[cfg(target_os = "windows")]
    {
        for subkey in [
            format!(
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Steam App {FM27_STEAM_APP_ID}"
            ),
            format!(
                r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Steam App {FM27_STEAM_APP_ID}"
            ),
        ] {
            if let Some(loc) =
                win_reg::read_reg_sz(win_reg::HKEY_LOCAL_MACHINE, &subkey, "InstallLocation")
            {
                let p = PathBuf::from(loc);
                if is_valid_fm27_dir(&p) {
                    return Some(inspect_fm27_dir(&p, Fm27DetectSource::Steam));
                }
            }
        }
    }

    let mut steam_libs: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "windows")]
    let steam_roots = steam_roots_from_registry();
    #[cfg(target_os = "macos")]
    let steam_roots = std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(|home| PathBuf::from(home).join("Library/Application Support/Steam"))
        .into_iter();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let steam_roots: Vec<PathBuf> = Vec::new();

    for root in steam_roots {
        if !steam_libs.iter().any(|p| p.eq_ignore_ascii_case_path(&root)) {
            steam_libs.push(root.clone());
        }
        let vdf = root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(text) = fs::read_to_string(&vdf) {
            for lib_str in parse_vdf_values(&text, "path") {
                let lib_path = PathBuf::from(lib_str);
                if lib_path.is_dir()
                    && !steam_libs
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case_path(&lib_path))
                {
                    steam_libs.push(lib_path);
                }
            }
        }
    }

    for lib in &steam_libs {
        let steamapps = lib.join("steamapps");
        let acf = steamapps.join(format!("appmanifest_{FM27_STEAM_APP_ID}.acf"));
        if let Ok(text) = fs::read_to_string(&acf) {
            for dir_name in parse_vdf_values(&text, "installdir") {
                let cand = steamapps.join("common").join(&dir_name);
                if is_valid_fm27_dir(&cand) {
                    return Some(inspect_fm27_dir(&cand, Fm27DetectSource::Steam));
                }
            }
        }
        for folder in ["Football Manager 27", "Football Manager 2027"] {
            let cand = steamapps.join("common").join(folder);
            if is_valid_fm27_dir(&cand) {
                return Some(inspect_fm27_dir(&cand, Fm27DetectSource::Steam));
            }
        }
    }

    #[cfg(target_os = "windows")]
    return discover_windows_fallback();
    #[cfg(not(target_os = "windows"))]
    None
}

#[cfg(target_os = "windows")]
fn discover_windows_fallback() -> Option<Fm27InstallInfo> {
    let epic_manifests = Path::new(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests");
    if let Ok(rd) = fs::read_dir(epic_manifests) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("item") {
                if let Ok(text) = fs::read_to_string(&p) {
                    let name = parse_json_string_field(&text, "DisplayName").unwrap_or_default();
                    let lower = name.to_ascii_lowercase();
                    if (lower.contains("football manager 27")
                        || lower.contains("football manager 2027"))
                        && !lower.contains("editor")
                    {
                        if let Some(loc) = parse_json_string_field(&text, "InstallLocation") {
                            let cand = PathBuf::from(loc);
                            if is_valid_fm27_dir(&cand) {
                                return Some(inspect_fm27_dir(&cand, Fm27DetectSource::Epic));
                            }
                        }
                    }
                }
            }
        }
    }

    for letter in b'C'..=b'Z' {
        let drive = format!("{}:\\", letter as char);
        let root = Path::new(&drive);
        if !root.is_dir() {
            continue;
        }
        for rel in [
            r"XboxGames\Football Manager 27\Content",
            r"XboxGames\Football Manager 2027\Content",
            r"XboxGames\Football Manager 27",
        ] {
            let cand = root.join(rel);
            if is_valid_fm27_dir(&cand) {
                return Some(inspect_fm27_dir(&cand, Fm27DetectSource::Xbox));
            }
        }
        for rel in [
            r"SteamLibrary\steamapps\common\Football Manager 27",
            r"Steam\steamapps\common\Football Manager 27",
            r"Program Files (x86)\Steam\steamapps\common\Football Manager 27",
            r"Program Files\Steam\steamapps\common\Football Manager 27",
            r"Program Files\Epic Games\FootballManager27",
            r"Program Files\Epic Games\Football Manager 27",
            r"Epic Games\FootballManager27",
            r"Epic Games\Football Manager 27",
            r"Games\Football Manager 27",
        ] {
            let cand = root.join(rel);
            if is_valid_fm27_dir(&cand) {
                return Some(inspect_fm27_dir(&cand, Fm27DetectSource::DriveScan));
            }
        }
    }

    None
}

/// Packages the complete installable Mod `.zip` without `sianim` patch entries.
#[cfg(test)]
pub fn package_mod_zip(
    origin: &ModAssetOrigin,
    cfg_text: &str,
    output_zip_path: &Path,
    heroes_path: Option<&Path>,
    lang: Lang,
) -> Result<(PackageSummary, ZipHeroes)> {
    package_mod_zip_with_sianim(origin, cfg_text, output_zip_path, heroes_path, None, lang)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LeverConfig;
    use crate::pe_exports::{synthetic_macho, synthetic_pe};
    use zip::ZipArchive;

    /// Exports of the v2.2.0 hook (scope, no Star).
    const V220_EXPORTS: [&str; 3] = [
        "fm27_hook_start",
        "fm27_hook_players_remapped",
        "fm27_hook_players_skipped_scope",
    ];
    /// Exports of the v2.3.0 hook (`crates/native-hook/src/lib.rs`).
    const V230_EXPORTS: [&str; 6] = [
        "fm27_hook_start",
        "fm27_hook_players_remapped",
        "fm27_hook_players_skipped_scope",
        "fm27_hook_star_players_gated",
        "fm27_hook_live_flair_boosts",
        "fm27_hook_hero_boosts",
    ];

    fn make_mock_mod_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("fm27_tuner_mock_mod_{tag}"));
        let _ = fs::remove_dir_all(&root);
        let plugin_dir = root.join("BepInEx").join("plugins").join(PLUGIN_DIR_NAME);
        fs::create_dir_all(&plugin_dir).unwrap();
        fs::write(plugin_dir.join(FILE_CSHARP_DLL), b"MZ_MOCK_CSHARP_PLUGIN_DLL").unwrap();
        fs::write(plugin_dir.join(FILE_NATIVE_DLL), b"MZ_MOCK_NATIVE_HOOK_DLL").unwrap();
        root
    }

    #[test]
    fn macos_layout_accepts_fresh_app_and_prefers_launcher_when_present() {
        let game = std::env::temp_dir().join("fm27_tuner_macos_layout_test");
        let _ = fs::remove_dir_all(&game);
        let data = game.join("fm.app/Contents/Resources/Data");
        fs::create_dir_all(&data).unwrap();
        assert!(is_valid_fm27_dir_for(&game, true));
        assert!(!is_valid_fm27_dir_for(&game, false));
        let info = data.join("app.info");
        fs::write(&info, "Sports Interactive\nFootball Manager 27\n").unwrap();
        assert!(is_valid_fm27_dir_for(&game, true));
        assert_eq!(bepinex_root_for(&game, true), game.join("BepInEx"));
        let launcher = game.join("FM27-BepInEx");
        fs::create_dir(&launcher).unwrap();
        let nested = launcher.join("BepInEx");
        assert_eq!(bepinex_root_for(&game, true), nested);
        fs::create_dir_all(nested.join("core")).unwrap();
        fs::write(nested.join("core/BepInEx.Unity.IL2CPP.dll"), b"MZ").unwrap();
        assert_eq!(bepinex_root_for(&game, true), nested);
        assert_eq!(bepinex_root_for(&game, false), game.join("BepInEx"));
        assert_eq!(
            display_plugin_rel_dir(&nested.join("plugins/FM27EngineTuner")),
            "FM27-BepInEx/BepInEx/plugins/FM27EngineTuner/"
        );
        assert_eq!(
            display_plugin_rel_dir(&game.join("BepInEx/plugins/FM27EngineTuner")),
            "BepInEx/plugins/FM27EngineTuner/"
        );
        if cfg!(target_os = "macos") {
            assert!(has_bepinex_il2cpp(&game));
            let origin = ModAssetOrigin::External(game.join("source"));
            let cfg = LeverConfig::balanced().serialize();
            let out = deploy_to_fm27_folder(&origin, &cfg, &game).unwrap();
            assert_eq!(out.plugin_dir, nested.join("plugins/FM27EngineTuner"));
            assert!(crate::app::installed_levers_path(&game).is_file());
        }
        for title in ["Football Manager 26", "Football Manager 27 Pre-Game Editor"] {
            fs::write(&info, title).unwrap();
            assert!(!is_valid_fm27_dir_for(&game, true));
        }
        fs::remove_file(info).unwrap();
        fs::create_dir(game.join("fm_Data")).unwrap();
        fs::write(game.join("fm_Data/app.info"), "Football Manager 26").unwrap();
        assert!(!is_valid_fm27_dir_for(&game, true));
        let editor = game.join("Football Manager 27 Editor");
        fs::create_dir_all(editor.join("fm.app")).unwrap();
        assert!(!is_valid_fm27_dir_for(&editor, true));
        fs::remove_dir_all(game).unwrap();
    }

    #[test]
    fn macho_hook_supports_scope_star_and_heroes() {
        let required = [HookFeature::MatchScope, HookFeature::StarFlair];
        let hook = synthetic_macho(&V230_EXPORTS);
        assert!(missing_hook_features(&hook, &required).is_empty());
        assert_eq!(missing_hook_features(&synthetic_macho(&V220_EXPORTS), &required), [HookFeature::StarFlair]);
        let root = make_mock_mod_root("mach_hook");
        let plugin = root.join("BepInEx/plugins/FM27EngineTuner");
        fs::write(plugin.join(FILE_NATIVE_DLL), hook).unwrap();
        assert_eq!(crate::hero_bundle::hook_supports_heroes(&plugin), crate::hero_bundle::HookHeroSupport::Supported);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn embedded_docs_and_optional_plugin_assets_are_valid() {
        assert!(BUNDLED_README_MD.len() > 200);
        assert!(BUNDLED_LICENSE_TXT.len() > 200);
        let license_str = std::str::from_utf8(BUNDLED_LICENSE_TXT).unwrap();
        assert!(license_str.contains("MIT"));

        if cfg!(feature = "bundle-plugin") {
            assert!(
                has_bundled_plugin(),
                "bundle-plugin feature requires embedded DLLs"
            );
        } else {
            assert!(
                !has_bundled_plugin(),
                "unbundled build must not embed staged DLLs unless --features bundle-plugin is enabled"
            );
        }
        if has_bundled_plugin() {
            let cs = BUNDLED_PLUGIN_DLL.unwrap();
            let nat = BUNDLED_HOOK_DLL.unwrap();
            #[cfg(feature = "bundle-plugin")]
            {
                let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
                let target_dir = std::env::var_os("CARGO_TARGET_DIR")
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| "target".into());
                let staged = workspace_root.join(target_dir).join("plugin-stage").join(FILE_NATIVE_DLL);
                let staged_bytes = fs::read(&staged).unwrap();
                assert!(
                    staged_bytes.as_slice() == nat,
                    "staged vs embedded native hook mismatch: stage={}B embedded={}B",
                    staged_bytes.len(),
                    nat.len()
                );
            }
            assert!(cs.len() > 1_000);
            assert!(nat.len() > 10_000);
            assert_eq!(&cs[..2], b"MZ");
            #[cfg(target_os = "windows")]
            assert_eq!(&nat[..2], b"MZ");
            #[cfg(target_os = "macos")]
            assert!(nat.starts_with(&[0xcf, 0xfa, 0xed, 0xfe]) || nat.starts_with(&[0xca, 0xfe, 0xba, 0xbe]));
            let exports = crate::pe_exports::hook_export_names(nat)
                .expect("bundled native hook must have a readable export table");
            let panel_exports = ["fm27_panel_read_snapshot", "fm27_panel_apply_op"];
            for name in V230_EXPORTS.into_iter().chain(panel_exports) {
                assert!(
                    exports.iter().any(|e| e == name),
                    "bundled {FILE_NATIVE_DLL} must export {name}: {exports:?}"
                );
            }
            if let Some(panel) = BUNDLED_PANEL_DLL {
                assert_eq!(&panel[..2], b"MZ");
            }
        }
    }

    #[test]
    fn package_zip_outputs_self_owned_fm27_engine_tuner_layout() {
        let mock_root = make_mock_mod_root("zip");
        let tmp_zip = std::env::temp_dir().join("fm27_tuner_unit_test.zip");
        let _ = fs::remove_file(&tmp_zip);
        let cfg_text = LeverConfig::balanced().serialize();

        let origin = if has_bundled_plugin() {
            ModAssetOrigin::Embedded
        } else {
            ModAssetOrigin::External(mock_root.clone())
        };
        let (summary, heroes) = package_mod_zip(&origin, &cfg_text, &tmp_zip, None, Lang::En).unwrap();
        assert_eq!(heroes, ZipHeroes::SkipNoFolder);
        let expect_panel = matches!(origin, ModAssetOrigin::Embedded) && BUNDLED_PANEL_DLL.is_some();
        let expected_entries = if expect_panel { 6 } else { 5 };
        assert_eq!(summary.entry_count, expected_entries);
        assert!(summary.total_bytes > 500);

        let f = File::open(&tmp_zip).unwrap();
        let mut ar = ZipArchive::new(f).unwrap();
        let mut names = Vec::new();
        for i in 0..ar.len() {
            names.push(ar.by_index(i).unwrap().name().to_string());
        }
        assert_eq!(names.len(), expected_entries);
        assert!(names.contains(&REL_CSHARP_DLL.to_string()));
        if expect_panel {
            assert!(names.contains(&REL_PANEL_DLL.to_string()));
        }
        assert!(names.contains(&REL_NATIVE_DLL.to_string()));
        #[cfg(feature = "bundle-plugin")]
        {
            let nat = BUNDLED_HOOK_DLL.unwrap();
            let mut zipped = Vec::new();
            ar.by_name(REL_NATIVE_DLL).unwrap().read_to_end(&mut zipped).unwrap();
            assert!(
                zipped.as_slice() == nat,
                "ZIP vs embedded native hook mismatch: ZIP={}B embedded={}B",
                zipped.len(),
                nat.len()
            );
        }
        assert!(names.contains(&REL_LEVERS_CFG.to_string()));
        assert!(names.contains(&REL_README_MD.to_string()));
        assert!(names.contains(&REL_LICENSE.to_string()));

        let _ = fs::remove_file(&tmp_zip);
        let _ = fs::remove_dir_all(&mock_root);
    }

    #[test]
    fn deploy_writes_self_owned_folder_and_overwrites_levers_without_backup() {
        let mock_root = make_mock_mod_root("deploy");
        let tmp_game = std::env::temp_dir().join("fm27_tuner_deploy_unit_test");
        let _ = fs::remove_dir_all(&tmp_game);
        fs::create_dir_all(&tmp_game).unwrap();
        fs::write(tmp_game.join("fm.exe"), b"").unwrap();

        let origin = if has_bundled_plugin() {
            ModAssetOrigin::Embedded
        } else {
            ModAssetOrigin::External(mock_root.clone())
        };
        let cfg1 = LeverConfig::balanced().serialize();
        let out1 = deploy_to_fm27_folder(&origin, &cfg1, &tmp_game).unwrap();
        assert!(out1.wrote_dlls);
        assert!(out1.plugin_installed);
        assert!(out1.plugin_dir.ends_with(PLUGIN_DIR_NAME));
        assert!(out1.plugin_dir.join(FILE_CSHARP_DLL).is_file());
        assert!(out1.plugin_dir.join(FILE_NATIVE_DLL).is_file());
        #[cfg(feature = "bundle-plugin")]
        {
            let nat = BUNDLED_HOOK_DLL.unwrap();
            let deployed = fs::read(out1.plugin_dir.join(FILE_NATIVE_DLL)).unwrap();
            assert!(
                deployed.as_slice() == nat,
                "deployed vs embedded native hook mismatch: deployed={}B embedded={}B",
                deployed.len(),
                nat.len()
            );
        }
        assert_eq!(
            fs::read_to_string(out1.plugin_dir.join(FILE_LEVERS_CFG)).unwrap(),
            cfg1
        );
        assert!(!out1.plugin_dir.join("backup").exists());
        assert!(!out1.plugin_dir.join("levers.cfg.bak").exists());
        assert!(!out1.plugin_dir.join("levers.cfg.orig.bak").exists());

        let cfg2 = LeverConfig::from_preset(crate::model::BuiltinPreset::Gentle50).serialize();
        let out2 = deploy_to_fm27_folder(&origin, &cfg2, &tmp_game).unwrap();
        assert_eq!(
            fs::read_to_string(out2.plugin_dir.join(FILE_LEVERS_CFG)).unwrap(),
            cfg2
        );
        assert!(!out2.plugin_dir.join("backup").exists());
        assert!(!out2.plugin_dir.join("levers.cfg.bak").exists());
        assert!(!out2.plugin_dir.join("levers.cfg.orig.bak").exists());

        save_levers_in_place(&tmp_game, &cfg1).unwrap();
        assert_eq!(
            fs::read_to_string(out2.plugin_dir.join(FILE_LEVERS_CFG)).unwrap(),
            cfg1
        );
        assert!(!out2.plugin_dir.join("backup").exists());
        assert!(!out2.plugin_dir.join("levers.cfg.bak").exists());
        assert!(!out2.plugin_dir.join("levers.cfg.orig.bak").exists());

        let info = inspect_fm27_dir(&tmp_game, Fm27DetectSource::Manual);
        assert!(info.has_mod_installed);
        assert!(info.existing_levers.is_some());

        let _ = fs::remove_dir_all(&tmp_game);
        let _ = fs::remove_dir_all(&mock_root);
    }

    #[test]
    fn unbundled_origin_deploys_levers_only_and_rejects_incomplete_zip() {
        let empty_origin_dir = std::env::temp_dir().join("fm27_tuner_empty_origin_test");
        let tmp_game = std::env::temp_dir().join("fm27_tuner_unbundled_deploy_test");
        let tmp_zip = std::env::temp_dir().join("fm27_tuner_unbundled_zip_test.zip");
        let _ = fs::remove_dir_all(&empty_origin_dir);
        let _ = fs::remove_dir_all(&tmp_game);
        let _ = fs::remove_file(&tmp_zip);
        fs::create_dir_all(&empty_origin_dir).unwrap();
        fs::create_dir_all(&tmp_game).unwrap();

        let origin = ModAssetOrigin::External(empty_origin_dir.clone());
        let cfg = LeverConfig::balanced().serialize();

        let out = deploy_to_fm27_folder(&origin, &cfg, &tmp_game).unwrap();
        assert!(!out.wrote_dlls);
        assert!(!out.plugin_installed);
        assert_eq!(
            fs::read_to_string(out.plugin_dir.join(FILE_LEVERS_CFG)).unwrap(),
            cfg
        );

        let err = package_mod_zip(&origin, &cfg, &tmp_zip, None, Lang::En).unwrap_err();
        assert!(err.to_string().contains("bundle-plugin"));
        assert!(!tmp_zip.exists());

        let _ = fs::remove_dir_all(&empty_origin_dir);
        let _ = fs::remove_dir_all(&tmp_game);
        let _ = fs::remove_file(&tmp_zip);
    }

    #[test]
    fn deploy_refuses_star_flair_cfg_next_to_a_hook_without_star_exports() {
        let tmp = std::env::temp_dir().join("fm27_tuner_star_hook_guard_test");
        let _ = fs::remove_dir_all(&tmp);
        let game = tmp.join("game");
        let dest = game.join("BepInEx").join("plugins").join(PLUGIN_DIR_NAME);
        fs::create_dir_all(&dest).unwrap();
        let old_cfg = LeverConfig::balanced().serialize();
        fs::write(dest.join(FILE_LEVERS_CFG), &old_cfg).unwrap();
        let old_hook = synthetic_pe(&V220_EXPORTS);
        fs::write(dest.join(FILE_NATIVE_DLL), &old_hook).unwrap();

        let mut star = LeverConfig::balanced();
        star.star_flair.mode = crate::model::StarFlairMode::VanillaCap;
        let star_text = star.serialize();
        let cfg_path = dest.join(FILE_LEVERS_CFG);
        assert_eq!(target_dir_missing_hook_features(&cfg_path, &star_text), vec![HookFeature::StarFlair]);
        assert!(target_dir_missing_hook_features(&cfg_path, &old_cfg).is_empty());

        let empty_origin = tmp.join("empty_origin");
        fs::create_dir_all(&empty_origin).unwrap();
        let unbundled = ModAssetOrigin::External(empty_origin);
        let out = deploy_to_fm27_folder(&unbundled, &star_text, &game).unwrap();
        assert_eq!(out.hook_missing_features, vec![HookFeature::StarFlair]);
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), old_cfg);

        let old_origin = tmp.join("old_origin");
        let old_origin_plugin = old_origin.join("BepInEx").join("plugins").join(PLUGIN_DIR_NAME);
        fs::create_dir_all(&old_origin_plugin).unwrap();
        fs::write(old_origin_plugin.join(FILE_CSHARP_DLL), b"MZ_CS").unwrap();
        fs::write(old_origin_plugin.join(FILE_NATIVE_DLL), &old_hook).unwrap();
        let out = deploy_to_fm27_folder(&ModAssetOrigin::External(old_origin.clone()), &star_text, &game)
            .unwrap();
        assert_eq!(out.hook_missing_features, vec![HookFeature::StarFlair]);
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), old_cfg);

        let mut tier_only = LeverConfig::balanced();
        tier_only.star_flair.t1.min_ca = 141;
        assert!(!tier_only.star_flair.is_enabled());
        let tier_text = tier_only.serialize();
        assert_eq!(required_hook_features(&tier_text), vec![HookFeature::StarFlair]);
        assert!(!deploy_to_fm27_folder(&unbundled, &tier_text, &game).unwrap().hook_missing_features.is_empty());

        fs::write(dest.join(FILE_NATIVE_DLL), b"MZ_garbage fm27_hook_star_players_gated").unwrap();
        let mut both = star.clone();
        both.scope = crate::model::MatchScope::WatchedOnly;
        assert_eq!(
            target_dir_missing_hook_features(&cfg_path, &both.serialize()),
            vec![HookFeature::MatchScope, HookFeature::StarFlair]
        );

        fs::write(dest.join(FILE_NATIVE_DLL), synthetic_pe(&V230_EXPORTS)).unwrap();
        let out = deploy_to_fm27_folder(&unbundled, &both.serialize(), &game).unwrap();
        assert!(out.hook_missing_features.is_empty());
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), both.serialize());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn required_hook_features_reads_directives_not_comments() {
        assert!(required_hook_features("# scope watched_only\n# star_flair_mode vanilla_cap\nremap 41 1 10 1 100\n").is_empty());
        assert_eq!(required_hook_features("\u{feff}scope all\n"), vec![HookFeature::MatchScope]);
        assert_eq!(
            required_hook_features("star_flair_mode off   # comment\nscope watched_only\n"),
            vec![HookFeature::MatchScope, HookFeature::StarFlair]
        );
        assert!(required_hook_features(&LeverConfig::balanced().serialize()).is_empty());
    }

    #[test]
    fn vdf_and_epic_manifest_parsers_extract_paths_cleanly() {
        let vdf = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
	}
}
"#;
        let paths = parse_vdf_values(vdf, "path");
        assert_eq!(
            paths,
            vec![
                r"C:\Program Files (x86)\Steam".to_string(),
                r"D:\SteamLibrary".to_string()
            ]
        );

        let epic = r#"{
  "DisplayName": "Football Manager 27",
  "InstallLocation": "E:\\Epic Games\\FootballManager27"
}"#;
        assert_eq!(
            parse_json_string_field(epic, "DisplayName").as_deref(),
            Some("Football Manager 27")
        );
        assert_eq!(
            parse_json_string_field(epic, "InstallLocation").as_deref(),
            Some(r"E:\Epic Games\FootballManager27")
        );
    }

    #[test]
    fn editor_folder_is_excluded_from_fm27_validation() {
        let tmp = std::env::temp_dir().join("fm27_tuner_editor_test");
        let ed = tmp.join("Football Manager 27 Editor");
        let game = tmp.join("Football Manager 27");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&ed).unwrap();
        fs::create_dir_all(&game).unwrap();
        fs::write(ed.join("fm.exe"), b"").unwrap();
        fs::write(game.join("fm.exe"), b"").unwrap();
        assert!(!is_valid_fm27_dir_for(&ed, false));
        assert!(is_valid_fm27_dir_for(&game, false));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn deploy_handles_locked_dll_and_overwrites_levers_without_backup() {
        let mock_root = make_mock_mod_root("locked_dll");
        let tmp_game = std::env::temp_dir().join("fm27_tuner_locked_dll_test");
        let _ = fs::remove_dir_all(&tmp_game);
        let dest_plugin = tmp_game
            .join("BepInEx")
            .join("plugins")
            .join(PLUGIN_DIR_NAME);
        fs::create_dir_all(&dest_plugin).unwrap();
        fs::write(tmp_game.join("fm.exe"), b"").unwrap();

        let existing_cs = dest_plugin.join(FILE_CSHARP_DLL);
        let existing_hook = dest_plugin.join(FILE_NATIVE_DLL);
        fs::write(&existing_cs, b"MZ_OLD_CSHARP_LOADER").unwrap();
        fs::write(&existing_hook, b"MZ_OLD_NATIVE_HOOK").unwrap();
        let mut perms = fs::metadata(&existing_hook).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&existing_hook, perms).unwrap();

        let origin = ModAssetOrigin::External(mock_root.clone());
        let cfg1 = LeverConfig::balanced().serialize();
        let out = deploy_to_fm27_folder(&origin, &cfg1, &tmp_game).unwrap();
        assert!(out.skipped_locked_dlls, "expected skipped_locked_dlls = true");
        assert!(!out.wrote_dlls, "wrote_dlls must be false when a DLL was skipped");
        assert!(out.plugin_installed);
        assert_eq!(
            fs::read_to_string(dest_plugin.join(FILE_LEVERS_CFG)).unwrap(),
            cfg1
        );

        let mut perms2 = fs::metadata(&existing_hook).unwrap().permissions();
        perms2.set_readonly(false);
        fs::set_permissions(&existing_hook, perms2).unwrap();

        let mut last_cfg = String::new();
        for i in 0..5 {
            last_cfg = format!("remap 22 1.5 -30.0 1 {}\n", 80 + i);
            let _ = deploy_to_fm27_folder(&origin, &last_cfg, &tmp_game).unwrap();
        }
        assert_eq!(
            fs::read_to_string(dest_plugin.join(FILE_LEVERS_CFG)).unwrap(),
            last_cfg
        );
        assert!(!dest_plugin.join("backup").exists());
        assert!(!dest_plugin.join("levers.cfg.bak").exists());
        assert!(!dest_plugin.join("levers.cfg.orig.bak").exists());

        let _ = fs::remove_dir_all(&tmp_game);
        let _ = fs::remove_dir_all(&mock_root);
    }

    #[test]
    fn rejects_fm26_via_app_info_and_requires_complete_bepinex_il2cpp() {
        let tmp = std::env::temp_dir().join("fm27_tuner_r2_identity_bepinex_test");
        let _ = fs::remove_dir_all(&tmp);

        let fm26 = tmp.join("Football Manager 26");
        fs::create_dir_all(fm26.join("fm_Data")).unwrap();
        fs::write(fm26.join("fm.exe"), b"").unwrap();
        fs::write(
            fm26.join("fm_Data").join("app.info"),
            "Sports Interactive\nFootball Manager 26\n",
        )
        .unwrap();
        assert!(!is_valid_fm27_dir_for(&fm26, false));

        let fm27 = tmp.join("MyCustomGameDir");
        fs::create_dir_all(fm27.join("fm_Data")).unwrap();
        fs::write(fm27.join("fm.exe"), b"").unwrap();
        fs::write(
            fm27.join("fm_Data").join("app.info"),
            "Sports Interactive\nFootball Manager 27\n",
        )
        .unwrap();
        assert!(is_valid_fm27_dir_for(&fm27, false));

        fs::write(fm27.join("winhttp.dll"), b"MZ").unwrap();
        assert!(!has_bepinex_il2cpp(&fm27));
        assert!(!inspect_fm27_dir(&fm27, Fm27DetectSource::Manual).has_bepinex);

        fs::create_dir_all(fm27.join("BepInEx").join("core")).unwrap();
        fs::write(
            fm27.join("BepInEx")
                .join("core")
                .join("BepInEx.Unity.IL2CPP.dll"),
            b"MZ",
        )
        .unwrap();
        assert!(has_bepinex_il2cpp(&fm27));
        assert!(inspect_fm27_dir(&fm27, Fm27DetectSource::Manual).has_bepinex);

        let _ = fs::remove_dir_all(&tmp);
    }

    /// `star_flair_*` lines of a levers.cfg text, in file order.
    fn star_lines(text: &str) -> Vec<String> {
        text.lines()
            .map(|l| l.split('#').next().unwrap_or("").trim())
            .filter(|l| l.starts_with("star_flair_"))
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn star_flair_lines_survive_load_preset_switch_edit_save_and_deploy() {
        use crate::model::{BuiltinPreset, MatchScope};
        for mode in ["commentary", "pressing"] {
            let original = format!(
                "# hand written\n\
                 remap 41 1.0 10.0 1 100\n\
                 star_flair_mode {mode}\n\
                 star_flair_tier 1 140 6000 or 70 70 78 44 none\n\
                 star_flair_tier 2 150 7000 and 80 79 86 62 PMtt\n\
                 star_flair_tier 3 165 8000 and 86 84 96 88 PMtt,PMok,PMoo,PMro\n"
            );
            let loaded = LeverConfig::parse_strict(&original).expect("valid star_flair levers.cfg");

            let mut cfg = loaded.with_preset_rules(BuiltinPreset::Gentle50);
            let baseline = LeverConfig::from_preset(BuiltinPreset::Gentle50);
            cfg.set_gap_a(41, 1.3, 1, &baseline);
            cfg.scope = MatchScope::WatchedOnly;

            let tmp = std::env::temp_dir().join(format!("fm27_tuner_star_roundtrip_{mode}"));
            let _ = fs::remove_dir_all(&tmp);
            let saved = export_levers_to_path(&tmp.join("levers.cfg"), &cfg.serialize()).unwrap();
            let saved_text = fs::read_to_string(&saved).unwrap();
            assert_eq!(star_lines(&saved_text), star_lines(&original), "save ({mode})");

            let game = tmp.join("game");
            fs::create_dir_all(&game).unwrap();
            let empty_origin = tmp.join("empty_origin");
            fs::create_dir_all(&empty_origin).unwrap();
            let out = deploy_to_fm27_folder(
                &ModAssetOrigin::External(empty_origin),
                &cfg.serialize(),
                &game,
            )
            .unwrap();
            let deployed_text = fs::read_to_string(out.plugin_dir.join(FILE_LEVERS_CFG)).unwrap();
            assert_eq!(star_lines(&deployed_text), star_lines(&original), "deploy ({mode})");
            let reloaded = LeverConfig::parse_strict(&deployed_text).unwrap();
            assert_eq!(reloaded.star_flair, loaded.star_flair, "reload ({mode})");
            assert_eq!(reloaded.scope, MatchScope::WatchedOnly);

            let _ = fs::remove_dir_all(&tmp);
        }
    }

    #[test]
    fn deploy_blocks_watched_only_cfg_over_locked_or_unbundled_pre_scope_dll() {
        let mock_root = make_mock_mod_root("scope_guard");
        let tmp_game = std::env::temp_dir().join("fm27_tuner_scope_guard_test");
        let _ = fs::remove_dir_all(&tmp_game);
        let dest_plugin = tmp_game
            .join("BepInEx")
            .join("plugins")
            .join(PLUGIN_DIR_NAME);
        fs::create_dir_all(&dest_plugin).unwrap();
        fs::write(tmp_game.join("fm.exe"), b"").unwrap();

        let existing_cs = dest_plugin.join(FILE_CSHARP_DLL);
        let existing_hook = dest_plugin.join(FILE_NATIVE_DLL);
        let existing_cfg = dest_plugin.join(FILE_LEVERS_CFG);
        let old_cfg = LeverConfig::balanced().serialize();
        fs::write(&existing_cs, b"MZ_OLD_CSHARP").unwrap();
        fs::write(&existing_hook, synthetic_pe(&["fm27_hook_start", "fm27_hook_players_remapped"])).unwrap();
        fs::write(&existing_cfg, &old_cfg).unwrap();

        let mut watched_cfg = LeverConfig::balanced();
        watched_cfg.scope = crate::model::MatchScope::WatchedOnly;
        let watched_text = watched_cfg.serialize();

        let empty_root = std::env::temp_dir().join("fm27_tuner_scope_guard_empty_origin");
        let _ = fs::remove_dir_all(&empty_root);
        fs::create_dir_all(&empty_root).unwrap();
        let unbundled_origin = ModAssetOrigin::External(empty_root.clone());

        assert_eq!(
            target_dir_missing_hook_features(&existing_cfg, &watched_text),
            vec![HookFeature::MatchScope]
        );
        assert!(target_dir_missing_hook_features(&existing_cfg, &old_cfg).is_empty());
        assert!(target_dir_missing_hook_features(
            &empty_root.join(FILE_LEVERS_CFG),
            &watched_text
        )
        .is_empty());

        let out_unbundled =
            deploy_to_fm27_folder(&unbundled_origin, &watched_text, &tmp_game).unwrap();
        assert_eq!(out_unbundled.hook_missing_features, vec![HookFeature::MatchScope]);
        assert!(!out_unbundled.skipped_locked_dlls);
        assert_eq!(fs::read_to_string(&existing_cfg).unwrap(), old_cfg);

        let mut perms = fs::metadata(&existing_hook).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&existing_hook, perms).unwrap();

        let origin = ModAssetOrigin::External(mock_root.clone());
        let out_locked = deploy_to_fm27_folder(&origin, &watched_text, &tmp_game).unwrap();
        assert_eq!(out_locked.hook_missing_features, vec![HookFeature::MatchScope]);
        assert!(out_locked.skipped_locked_dlls);
        assert_eq!(fs::read_to_string(&existing_cfg).unwrap(), old_cfg);

        let mut perms2 = fs::metadata(&existing_hook).unwrap().permissions();
        perms2.set_readonly(false);
        fs::set_permissions(&existing_hook, perms2).unwrap();

        fs::write(&existing_hook, synthetic_pe(&V220_EXPORTS)).unwrap();
        assert!(target_dir_missing_hook_features(&existing_cfg, &watched_text).is_empty());
        let out_unbundled_new =
            deploy_to_fm27_folder(&unbundled_origin, &watched_text, &tmp_game).unwrap();
        assert!(out_unbundled_new.hook_missing_features.is_empty());
        assert_eq!(fs::read_to_string(&existing_cfg).unwrap(), watched_text);

        let _ = fs::remove_dir_all(&empty_root);
        let _ = fs::remove_dir_all(&tmp_game);
        let _ = fs::remove_dir_all(&mock_root);
    }

    #[test]
    fn zip_bundles_sianim_entries_only_when_patch_has_changes() {
        let mock_root = make_mock_mod_root("zip_sianim");
        let tmp_zip = std::env::temp_dir().join("fm27_tuner_sianim_zip_test.zip");
        let _ = fs::remove_file(&tmp_zip);
        let cfg_text = LeverConfig::balanced().serialize();
        let origin = ModAssetOrigin::External(mock_root.clone());

        let empty_patch = fm27_sandbox::patch::SianimPatchConfig::default();
        let (s0, _) = package_mod_zip_with_sianim(&origin, &cfg_text, &tmp_zip, None, Some(&empty_patch), Lang::En).unwrap();
        assert_eq!(s0.entry_count, 5);

        let mut active_patch = fm27_sandbox::patch::SianimPatchConfig {
            enabled_hidden_ids: vec![5098, 5130],
            ..Default::default()
        };
        active_patch.rare.fallback_cost_threshold = Some(9999.0);
        let (s1, _) = package_mod_zip_with_sianim(&origin, &cfg_text, &tmp_zip, None, Some(&active_patch), Lang::En).unwrap();
        assert_eq!(s1.entry_count, 9);
        let mut ar = ZipArchive::new(File::open(&tmp_zip).unwrap()).unwrap();
        let names: Vec<String> = (0..ar.len()).map(|i| ar.by_index(i).unwrap().name().to_string()).collect();
        assert!(names.iter().any(|n| n == "sianim_patches/schemas/kick_skill_rare.json"));
        assert!(names.iter().any(|n| n == "sianim_patches/pack_patch_manifest.json"));
        assert!(names.iter().any(|n| n == "sianim_patches/apply_sianim_patches.ps1"));
        assert!(names.iter().any(|n| n == "sianim_patches/revert_sianim_patches.ps1"));

        let _ = fs::remove_file(&tmp_zip);
        let _ = fs::remove_dir_all(&mock_root);
    }

    #[test]
    fn deploy_never_touches_sianim_unless_explicitly_opted_in() {
        let mock_root = make_mock_mod_root("optin_sianim");
        let tmp_game = std::env::temp_dir().join("fm27_tuner_optin_sianim_test");
        let _ = fs::remove_dir_all(&tmp_game);
        let anim_dir = tmp_game.join("shared/data/sianim/animations");
        fs::create_dir_all(&anim_dir).unwrap();
        fs::write(tmp_game.join("fm.exe"), b"").unwrap();
        fs::write(anim_dir.join("pack.cat"), b"FAKE_PACK_NOT_2720").unwrap();
        let origin = ModAssetOrigin::External(mock_root.clone());
        let cfg = LeverConfig::balanced().serialize();

        let out_none = deploy_to_fm27_folder_with_sianim(&origin, &cfg, &tmp_game, None, Lang::En).unwrap();
        assert!(out_none.sianim_applied.is_none());
        assert_eq!(fs::read(anim_dir.join("pack.cat")).unwrap(), b"FAKE_PACK_NOT_2720");

        let mut active_patch = fm27_sandbox::patch::SianimPatchConfig::default();
        active_patch.enabled_hidden_ids.push(5098);
        let err = deploy_to_fm27_folder_with_sianim(&origin, &cfg, &tmp_game, Some(&active_patch), Lang::En).unwrap_err();
        assert!(err.to_string().contains("SHA-256"), "{err}");
        assert_eq!(fs::read(anim_dir.join("pack.cat")).unwrap(), b"FAKE_PACK_NOT_2720");

        let tmp_preflight = std::env::temp_dir().join("fm27_tuner_optin_preflight_test");
        let _ = fs::remove_dir_all(&tmp_preflight);
        let p_anim = tmp_preflight.join("shared/data/sianim/animations");
        let p_bdir = fm27_sandbox::patch::backup_dir(&tmp_preflight);
        fs::create_dir_all(&p_anim).unwrap();
        fs::create_dir_all(&p_bdir).unwrap();
        fs::write(tmp_preflight.join("fm.exe"), b"").unwrap();
        fs::write(p_anim.join("pack.cat"), b"BAD_PACK").unwrap();
        fs::write(p_bdir.join("manifest.json"), b"{corrupt").unwrap();
        let err2 = deploy_to_fm27_folder_with_sianim(&origin, &cfg, &tmp_preflight, Some(&active_patch), Lang::En).unwrap_err();
        assert!(!err2.to_string().is_empty());
        assert!(!tmp_preflight.join("BepInEx/plugins/FM27EngineTuner/levers.cfg").exists());
        assert!(!tmp_preflight.join(REL_NATIVE_DLL).exists());

        let _ = fs::remove_dir_all(&tmp_preflight);
        let _ = fs::remove_dir_all(&tmp_game);
        let _ = fs::remove_dir_all(&mock_root);
    }

    #[test]
    fn scan_conflicting_plugins_detects_realfootball_and_other_levers_with_depth_and_exclusions() {
        let tmp_game = std::env::temp_dir().join("fm27_tuner_conflict_scan_test");
        let _ = fs::remove_dir_all(&tmp_game);
        let plugins = tmp_game.join("BepInEx").join("plugins");
        let own = plugins.join("fm27enginetuner");
        let rf_dir = plugins.join("RealFootball");
        let other_dir = plugins.join("AnotherMod");
        let disabled_dir = plugins.join("RealFootball.disabled");
        let depth3 = plugins.join("a").join("b").join("c");
        let depth4 = depth3.join("d");
        for d in [&own, &rf_dir, &other_dir, &disabled_dir, &depth3, &depth4] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(tmp_game.join("fm.exe"), b"").unwrap();
        fs::write(own.join("levers.cfg"), b"remap 38 1 0 1 100\n").unwrap();
        fs::write(own.join(FILE_NATIVE_DLL), b"MZ").unwrap();
        fs::write(rf_dir.join("realfootball_native.dll.disabled"), b"MZ").unwrap();
        fs::write(other_dir.join("levers.cfg.bak"), b"").unwrap();
        fs::write(disabled_dir.join("realfootball_native.dll"), b"MZ").unwrap();
        fs::write(plugins.join("UnityExplorer.dll"), b"MZ").unwrap();
        fs::write(depth4.join("realfootball_deep.dll"), b"MZ").unwrap();
        fs::write(rf_dir.join("RealFootball_Native.DLL"), b"MZ").unwrap();
        fs::write(other_dir.join("LEVERS.CFG"), b"remap 22 1 0 1 100\n").unwrap();
        fs::write(depth3.join("realfootball27.dll"), b"MZ").unwrap();

        let info = inspect_fm27_dir(&tmp_game, Fm27DetectSource::Manual);
        assert_eq!(info.conflicting_plugins.len(), 3);
        assert_eq!(info.conflicting_plugins[0].kind, ConflictKind::RealFootball);
        assert_eq!(info.conflicting_plugins[0].rel_path, "a/b/c/realfootball27.dll");
        assert_eq!(info.conflicting_plugins[1].kind, ConflictKind::RealFootball);
        assert_eq!(
            info.conflicting_plugins[1].rel_path,
            "RealFootball/RealFootball_Native.DLL"
        );
        assert_eq!(info.conflicting_plugins[2].kind, ConflictKind::OtherLeversMod);
        assert_eq!(info.conflicting_plugins[2].rel_path, "AnotherMod/LEVERS.CFG");

        fs::remove_file(rf_dir.join("RealFootball_Native.DLL")).unwrap();
        fs::remove_file(other_dir.join("LEVERS.CFG")).unwrap();
        fs::remove_file(depth3.join("realfootball27.dll")).unwrap();
        assert!(scan_conflicting_plugins(&plugins).is_empty());
        fs::write(plugins.join("librealfootball_native.dylib"), b"test").unwrap();
        fs::write(plugins.join("RealFootball.DYLIB"), b"test").unwrap();
        let conflicts = scan_conflicting_plugins(&plugins);
        assert_eq!(conflicts.len(), 2);
        assert!(conflicts.iter().all(|entry| entry.kind == ConflictKind::RealFootball));

        let _ = fs::remove_dir_all(&tmp_game);
    }
}
