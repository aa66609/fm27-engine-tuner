use anyhow::{Context, Result, bail};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

include!(concat!(env!("OUT_DIR"), "/bundled_plugin.rs"));

pub const PLUGIN_DIR_NAME: &str = "FM27EngineTuner";
pub const FILE_CSHARP_DLL: &str = "FM27EngineTuner.dll";
pub const FILE_NATIVE_DLL: &str = "fm27_engine_hook.dll";
pub const FILE_LEVERS_CFG: &str = "levers.cfg";
#[allow(dead_code)]
pub const FILE_LOG_NAME: &str = "FM27EngineTuner.log";

pub const REL_CSHARP_DLL: &str = "BepInEx/plugins/FM27EngineTuner/FM27EngineTuner.dll";
pub const REL_NATIVE_DLL: &str = "BepInEx/plugins/FM27EngineTuner/fm27_engine_hook.dll";
pub const REL_LEVERS_CFG: &str = "BepInEx/plugins/FM27EngineTuner/levers.cfg";
pub const REL_README_MD: &str = "README.md";
pub const REL_LICENSE: &str = "LICENSE";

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
        let hook_len = BUNDLED_HOOK_DLL.map(|b| b.len() as u64).unwrap_or(0);
        Self {
            origin: ModAssetOrigin::Embedded,
            files: vec![
                BundleFileStatus {
                    rel_path: REL_CSHARP_DLL,
                    required: true,
                    exists: BUNDLED_PLUGIN_DLL.is_some(),
                    embedded: BUNDLED_PLUGIN_DLL.is_some(),
                    bytes: plugin_len,
                },
                BundleFileStatus {
                    rel_path: REL_NATIVE_DLL,
                    required: true,
                    exists: BUNDLED_HOOK_DLL.is_some(),
                    embedded: BUNDLED_HOOK_DLL.is_some(),
                    bytes: hook_len,
                },
                BundleFileStatus {
                    rel_path: REL_LEVERS_CFG,
                    required: false,
                    exists: true,
                    embedded: true,
                    bytes: current_cfg_bytes as u64,
                },
                BundleFileStatus {
                    rel_path: REL_README_MD,
                    required: false,
                    exists: true,
                    embedded: true,
                    bytes: BUNDLED_README_MD.len() as u64,
                },
                BundleFileStatus {
                    rel_path: REL_LICENSE,
                    required: false,
                    exists: true,
                    embedded: true,
                    bytes: BUNDLED_LICENSE_TXT.len() as u64,
                },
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

    pub fn external_root(&self) -> Option<&Path> {
        match &self.origin {
            ModAssetOrigin::Embedded => None,
            ModAssetOrigin::External(p) => Some(p.as_path()),
        }
    }

    pub fn levers_path(&self) -> Option<PathBuf> {
        self.external_root().map(|root| {
            root.join("BepInEx")
                .join("plugins")
                .join(PLUGIN_DIR_NAME)
                .join(FILE_LEVERS_CFG)
        })
    }

    pub fn plugin_dir(&self) -> Option<PathBuf> {
        self.external_root()
            .map(|root| root.join("BepInEx").join("plugins").join(PLUGIN_DIR_NAME))
    }
}

#[allow(dead_code)]
pub fn is_valid_mod_root(dir: &Path) -> bool {
    let plugin = dir.join("BepInEx").join("plugins").join(PLUGIN_DIR_NAME);
    plugin.join(FILE_CSHARP_DLL).is_file() && plugin.join(FILE_NATIVE_DLL).is_file()
}

/// Normalizes a user-chosen path (mod root, `BepInEx`, or `FM27EngineTuner` plugin folder) to the mod root.
#[allow(dead_code)]
pub fn normalize_mod_root(selected: &Path) -> Option<PathBuf> {
    if is_valid_mod_root(selected) {
        return Some(selected.to_path_buf());
    }
    if let Some(parent) = selected.parent() {
        if is_valid_mod_root(parent) {
            return Some(parent.to_path_buf());
        }
    }
    if selected.join(FILE_CSHARP_DLL).is_file() && selected.join(FILE_NATIVE_DLL).is_file() {
        if let Some(root) = selected
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
        {
            if is_valid_mod_root(root) {
                return Some(root.to_path_buf());
            }
        }
    }
    None
}

#[allow(dead_code)]
pub fn inspect_external_mod_source(mod_root: &Path) -> ModSourceStatus {
    let entries: &[(&'static str, bool)] = &[
        (REL_CSHARP_DLL, true),
        (REL_NATIVE_DLL, true),
        (REL_LEVERS_CFG, false),
        (REL_README_MD, false),
        (REL_LICENSE, false),
    ];

    let files = entries
        .iter()
        .map(|&(rel, required)| {
            let full = mod_root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
            match fs::metadata(&full) {
                Ok(meta) if meta.is_file() => BundleFileStatus {
                    rel_path: rel,
                    required,
                    exists: true,
                    embedded: false,
                    bytes: meta.len(),
                },
                _ => BundleFileStatus {
                    rel_path: rel,
                    required,
                    exists: false,
                    embedded: false,
                    bytes: 0,
                },
            }
        })
        .collect();

    ModSourceStatus {
        origin: ModAssetOrigin::External(mod_root.to_path_buf()),
        files,
    }
}

/// Reads an asset payload from either the embedded binary or an optional external mod folder.
fn load_asset_bytes(origin: &ModAssetOrigin, rel: &str) -> Result<Option<Vec<u8>>> {
    match origin {
        ModAssetOrigin::Embedded => {
            let slice: Option<&[u8]> = match rel {
                REL_CSHARP_DLL => BUNDLED_PLUGIN_DLL,
                REL_NATIVE_DLL => BUNDLED_HOOK_DLL,
                REL_README_MD => Some(BUNDLED_README_MD),
                REL_LICENSE => Some(BUNDLED_LICENSE_TXT),
                _ => None,
            };
            Ok(slice.map(|s| s.to_vec()))
        }
        ModAssetOrigin::External(mod_root) => {
            let src = mod_root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
            if !src.is_file() {
                // Fallback to embedded workspace docs for README.md / LICENSE when external folder omits them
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

/// Saves `levers.cfg` atomically to any chosen path (creates parent dirs if needed).
pub fn export_levers_to_path(target_path: &Path, cfg_text: &str) -> Result<PathBuf> {
    if let Some(parent) = target_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create directory {}", parent.display()))?;
        }
    }
    let tmp = target_path.with_extension("cfg.tmp");
    fs::write(&tmp, cfg_text.as_bytes())
        .with_context(|| format!("Failed to write temporary file {}", tmp.display()))?;
    fs::rename(&tmp, target_path)
        .or_else(|_| {
            fs::copy(&tmp, target_path)?;
            let _ = fs::remove_file(&tmp);
            Ok::<_, std::io::Error>(())
        })
        .with_context(|| format!("Failed to write config file {}", target_path.display()))?;
    Ok(target_path.to_path_buf())
}

/// Saves `levers.cfg` directly into an external mod root (atomically overwriting any existing file).
#[allow(dead_code)]
pub fn save_levers_in_place(mod_root: &Path, cfg_text: &str) -> Result<PathBuf> {
    let plugin_dir = mod_root
        .join("BepInEx")
        .join("plugins")
        .join(PLUGIN_DIR_NAME);
    fs::create_dir_all(&plugin_dir)
        .with_context(|| format!("Failed to create directory {}", plugin_dir.display()))?;

    let target = plugin_dir.join(FILE_LEVERS_CFG);
    export_levers_to_path(&target, cfg_text)
}

#[derive(Debug, Clone)]
pub struct PackageSummary {
    pub output_path: PathBuf,
    pub entry_count: usize,
    pub total_bytes: u64,
}

/// Packages the complete installable Mod `.zip` containing:
/// - `BepInEx/plugins/FM27EngineTuner/FM27EngineTuner.dll`
/// - `BepInEx/plugins/FM27EngineTuner/fm27_engine_hook.dll`
/// - `BepInEx/plugins/FM27EngineTuner/levers.cfg`
/// - `README.md`
/// - `LICENSE`
pub fn package_mod_zip(
    origin: &ModAssetOrigin,
    cfg_text: &str,
    output_zip_path: &Path,
) -> Result<PackageSummary> {
    // Validate required DLL payloads before creating the output archive on disk
    let mut dll_payloads: Vec<(&'static str, Vec<u8>)> = Vec::with_capacity(2);
    for rel in [REL_CSHARP_DLL, REL_NATIVE_DLL] {
        let Some(buf) = load_asset_bytes(origin, rel)? else {
            bail!(
                "Missing required plugin binary `{rel}`. Build with `--features bundle-plugin` (or run scripts/build-release.ps1) to bundle the FM27EngineTuner plugin DLLs."
            );
        };
        if buf.is_empty() {
            bail!("Plugin binary `{rel}` is empty");
        }
        dll_payloads.push((rel, buf));
    }

    if let Some(parent) = output_zip_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let file = File::create(output_zip_path)
        .with_context(|| format!("Failed to create ZIP archive: {}", output_zip_path.display()))?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    // 1. Required self-owned plugin DLLs
    for (rel, buf) in dll_payloads {
        zip.start_file(rel, opts)?;
        zip.write_all(&buf)?;
    }

    // 2. Custom tuned levers.cfg
    zip.start_file(REL_LEVERS_CFG, opts)?;
    zip.write_all(cfg_text.as_bytes())?;

    // 3. Docs (README.md, LICENSE)
    for rel in [REL_README_MD, REL_LICENSE] {
        if let Some(buf) = load_asset_bytes(origin, rel)? {
            zip.start_file(rel, opts)?;
            zip.write_all(&buf)?;
        }
    }

    zip.finish()?;

    // Verify archive integrity immediately
    let verify_file = File::open(output_zip_path)?;
    let meta_bytes = verify_file.metadata()?.len();
    let mut archive = ZipArchive::new(verify_file)?;
    let entry_count = archive.len();
    for i in 0..entry_count {
        let entry = archive.by_index(i)?;
        if entry.name().ends_with(".dll") && entry.size() == 0 {
            bail!("Verification failed: packaged {} is 0 bytes", entry.name());
        }
    }

    Ok(PackageSummary {
        output_path: output_zip_path.to_path_buf(),
        entry_count,
        total_bytes: meta_bytes,
    })
}

#[derive(Debug, Clone)]
pub struct DeployOutcome {
    pub plugin_dir: PathBuf,
    pub has_bepinex_core: bool,
    pub wrote_dlls: bool,
    pub skipped_locked_dlls: bool,
    pub plugin_installed: bool,
    /// Features `levers.cfg` needs that the `fm27_engine_hook.dll` left in the plugin folder
    /// (after any DLL update) does not export. When non-empty, `levers.cfg` is intentionally NOT
    /// written: an older hook rejects the whole file, on hot-reload and at startup.
    pub hook_missing_features: Vec<HookFeature>,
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
            Self::StarFlair => &["fm27_hook_star_players_gated", "fm27_hook_plan_b_boosts"],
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
    let exports = crate::pe_exports::pe_export_names(hook_bytes).unwrap_or_default();
    required
        .iter()
        .copied()
        .filter(|f| !f.required_exports().iter().all(|e| exports.iter().any(|x| x == e)))
        .collect()
}

/// Features `cfg_text` needs that the `fm27_engine_hook.dll` next to `target_cfg_path` lacks.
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

/// Checks whether BepInEx 6 (IL2CPP) is genuinely installed in `dir`
/// (requires both the Doorstop proxy `winhttp.dll` and `BepInEx/core/BepInEx.Unity.IL2CPP.dll`).
pub fn has_bepinex_il2cpp(dir: &Path) -> bool {
    dir.join("winhttp.dll").is_file()
        && dir
            .join("BepInEx")
            .join("core")
            .join("BepInEx.Unity.IL2CPP.dll")
            .is_file()
}

/// Deploys `FM27EngineTuner` (`FM27EngineTuner.dll`, `fm27_engine_hook.dll`, and custom `levers.cfg`)
/// directly into `<fm27_game_dir>/BepInEx/plugins/FM27EngineTuner/`.
///
/// - Skips overwriting DLLs whose on-disk bytes already match, allowing safe match-to-match
///   `levers.cfg` hot-reload even while FM27 holds the DLLs loaded in memory.
/// - If an existing DLL is locked/read-only (e.g., FM27 running with an older DLL), sets
///   `skipped_locked_dlls = true` and `wrote_dlls = false` while still updating `levers.cfg`.
/// - Atomically overwrites `levers.cfg` cleanly without creating backup files or folders.
/// - In source-only unbundled builds (where plugin DLLs were not embedded), writes `levers.cfg`
///   cleanly and reports `wrote_dlls = false` so the UI can surface a clear localized hint.
pub fn deploy_to_fm27_folder(
    origin: &ModAssetOrigin,
    cfg_text: &str,
    fm27_game_dir: &Path,
) -> Result<DeployOutcome> {
    let has_bepinex_core = has_bepinex_il2cpp(fm27_game_dir);

    let dest_plugin_dir = fm27_game_dir
        .join("BepInEx")
        .join("plugins")
        .join(PLUGIN_DIR_NAME);
    fs::create_dir_all(&dest_plugin_dir)
        .with_context(|| format!("Failed to create deploy directory {}", dest_plugin_dir.display()))?;

    let mut wrote_dlls = false;
    let mut skipped_locked_dlls = false;
    let csharp_bytes = load_asset_bytes(origin, REL_CSHARP_DLL)?;
    let native_bytes = load_asset_bytes(origin, REL_NATIVE_DLL)?;

    if let (Some(cs_buf), Some(nat_buf)) = (csharp_bytes, native_bytes) {
        for (fname, buf) in [(FILE_CSHARP_DLL, cs_buf), (FILE_NATIVE_DLL, nat_buf)] {
            let dst = dest_plugin_dir.join(fname);
            // Skip writing if identical on disk (avoids Windows sharing violation while FM27 is running).
            if dst.is_file() && fs::read(&dst).ok().as_deref() == Some(buf.as_slice()) {
                continue;
            }
            if let Err(err) = fs::write(&dst, &buf) {
                // If an existing DLL is locked by a running FM27 process or marked read-only,
                // keep going so levers.cfg hot-reloads, and surface a warning to the user.
                let is_locked = dst.is_file()
                    && (err.kind() == std::io::ErrorKind::PermissionDenied
                        || matches!(err.raw_os_error(), Some(5 | 32 | 1224)));
                if is_locked {
                    skipped_locked_dlls = true;
                    continue;
                }
                return Err(err).with_context(|| {
                    format!("Failed to write {} to {}", fname, dst.display())
                });
            }
        }
        wrote_dlls = !skipped_locked_dlls;
    }

    let plugin_installed = dest_plugin_dir.join(FILE_CSHARP_DLL).is_file()
        && dest_plugin_dir.join(FILE_NATIVE_DLL).is_file();

    let dest_cfg = dest_plugin_dir.join(FILE_LEVERS_CFG);

    // Fail-safe upgrade guard: inspect the hook DLL that is now in the plugin folder (freshly
    // written, already identical, or an older one we could not replace) before writing
    // `levers.cfg`. A hook that does not export the markers for every directive in the file
    // (pre-scope v2.1.0, pre-Star v2.2.0) rejects the whole file on hot-reload and startup.
    let hook_missing_features = target_dir_missing_hook_features(&dest_cfg, cfg_text);
    if !hook_missing_features.is_empty() {
        return Ok(DeployOutcome {
            plugin_dir: dest_plugin_dir,
            has_bepinex_core,
            wrote_dlls,
            skipped_locked_dlls,
            plugin_installed,
            hook_missing_features,
        });
    }

    export_levers_to_path(&dest_cfg, cfg_text)?;

    Ok(DeployOutcome {
        plugin_dir: dest_plugin_dir,
        has_bepinex_core,
        wrote_dlls,
        skipped_locked_dlls,
        plugin_installed,
        hook_missing_features: Vec::new(),
    })
}

/// Opens a file's containing folder (selecting the file) or directory in Windows Explorer.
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
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
    }
}

// =============================================================================
// FM27 Automatic Installation Discovery (Steam / Epic / Xbox / Drive Fallback)
// =============================================================================

pub const FM27_STEAM_APP_ID: &str = "4530370";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fm27DetectSource {
    Steam,
    Epic,
    Xbox,
    DriveScan,
    Manual,
}

#[derive(Debug, Clone)]
pub struct Fm27InstallInfo {
    pub path: PathBuf,
    pub source: Fm27DetectSource,
    pub has_bepinex: bool,
    pub has_mod_installed: bool,
    pub existing_levers: Option<PathBuf>,
}

/// Validates that `dir` is an actual Football Manager 27 installation (excluding FM26/older versions
/// and Pre-Game Editor folders).
pub fn is_valid_fm27_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    // Exclude Pre-Game Editor folders explicitly
    if let Some(name) = dir.file_name().and_then(|n| n.to_str()) {
        let lower_name = name.to_ascii_lowercase();
        if lower_name.contains("editor") {
            return false;
        }
    }
    let has_game_files = dir.join("fm.exe").is_file()
        || (dir.join("GameAssembly.dll").is_file() && dir.join("fm_Data").is_dir());
    if !has_game_files {
        return false;
    }

    // When Unity's `fm_Data/app.info` is present, verify product identity explicitly
    // (distinguishes Football Manager 27 from Football Manager 26 even under custom folder names).
    let app_info = dir.join("fm_Data").join("app.info");
    if app_info.is_file() {
        if let Ok(info_text) = fs::read_to_string(&app_info) {
            let lower = info_text.to_ascii_lowercase();
            return lower.contains("football manager 27")
                || lower.contains("football manager 2027");
        }
    }

    // Fallback when `fm_Data/app.info` is absent (e.g. minimal mock directories):
    // reject folder names that clearly denote a different Football Manager year (e.g. FM26).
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
/// walks up to the game root containing `fm.exe`.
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
    let plugins_root = dir.join("BepInEx").join("plugins");
    let plugin_dir = plugins_root.join(PLUGIN_DIR_NAME);
    let has_mod_installed =
        plugin_dir.join(FILE_CSHARP_DLL).is_file() && plugin_dir.join(FILE_NATIVE_DLL).is_file();
    let cfg = plugin_dir.join(FILE_LEVERS_CFG);
    let existing_levers = if cfg.is_file() { Some(cfg) } else { None };
    Fm27InstallInfo {
        path: dir.to_path_buf(),
        source,
        has_bepinex,
        has_mod_installed,
        existing_levers,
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

    pub const HKEY_CURRENT_USER: isize = -2147483647_i32 as isize; // 0x80000001
    pub const HKEY_LOCAL_MACHINE: isize = -2147483646_i32 as isize; // 0x80000002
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
    // 1a. Direct Steam Uninstall Registry entry for FM27 (AppID 4530370)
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

    // 1b. Steam libraryfolders.vdf + appmanifest_4530370.acf
    let mut steam_libs: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "windows")]
    let steam_roots = steam_roots_from_registry();
    #[cfg(not(target_os = "windows"))]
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
        // Check exact FM27 Steam AppManifest first
        let acf = steamapps.join(format!("appmanifest_{FM27_STEAM_APP_ID}.acf"));
        if let Ok(text) = fs::read_to_string(&acf) {
            for dir_name in parse_vdf_values(&text, "installdir") {
                let cand = steamapps.join("common").join(&dir_name);
                if is_valid_fm27_dir(&cand) {
                    return Some(inspect_fm27_dir(&cand, Fm27DetectSource::Steam));
                }
            }
        }
        // Fallback: direct folder names under steamapps/common
        for folder in ["Football Manager 27", "Football Manager 2027"] {
            let cand = steamapps.join("common").join(folder);
            if is_valid_fm27_dir(&cand) {
                return Some(inspect_fm27_dir(&cand, Fm27DetectSource::Steam));
            }
        }
    }

    // 2. Epic Games Store manifests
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

    // 3 & 4. Xbox / PC Game Pass & Common Drive-Root Libraries (C..=Z)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LeverConfig;
    use crate::pe_exports::synthetic_pe;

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
        "fm27_hook_plan_b_boosts",
        "fm27_hook_hero_boosts",
    ];

    fn make_mock_mod_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("fm27_tuner_mock_mod_{tag}"));
        let _ = fs::remove_dir_all(&root);
        let plugin_dir = root.join("BepInEx").join("plugins").join(PLUGIN_DIR_NAME);
        fs::create_dir_all(&plugin_dir).unwrap();
        // Minimal MZ-prefixed mock payloads
        fs::write(plugin_dir.join(FILE_CSHARP_DLL), b"MZ_MOCK_CSHARP_PLUGIN_DLL").unwrap();
        fs::write(plugin_dir.join(FILE_NATIVE_DLL), b"MZ_MOCK_NATIVE_HOOK_DLL").unwrap();
        root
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
            assert!(cs.len() > 1_000);
            assert!(nat.len() > 10_000);
            assert_eq!(&cs[..2], b"MZ");
            assert_eq!(&nat[..2], b"MZ");
            let exports = crate::pe_exports::pe_export_names(nat)
                .expect("bundled fm27_engine_hook.dll must have a readable export table");
            for name in V230_EXPORTS {
                assert!(
                    exports.iter().any(|e| e == name),
                    "bundled fm27_engine_hook.dll must export {name}: {exports:?}"
                );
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
        let summary = package_mod_zip(&origin, &cfg_text, &tmp_zip).unwrap();
        assert_eq!(summary.entry_count, 5);
        assert!(summary.total_bytes > 500);

        let f = File::open(&tmp_zip).unwrap();
        let mut ar = ZipArchive::new(f).unwrap();
        let mut names = Vec::new();
        for i in 0..ar.len() {
            names.push(ar.by_index(i).unwrap().name().to_string());
        }
        assert_eq!(names.len(), 5);
        assert!(names.contains(&REL_CSHARP_DLL.to_string()));
        assert!(names.contains(&REL_NATIVE_DLL.to_string()));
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
        assert_eq!(
            fs::read_to_string(out1.plugin_dir.join(FILE_LEVERS_CFG)).unwrap(),
            cfg1
        );
        assert!(!out1.plugin_dir.join("backup").exists());
        assert!(!out1.plugin_dir.join("levers.cfg.bak").exists());
        assert!(!out1.plugin_dir.join("levers.cfg.orig.bak").exists());

        // Second deploy overwrites levers.cfg cleanly with NO backup/ folder or .bak file
        let cfg2 = LeverConfig::from_preset(crate::model::BuiltinPreset::Gentle50).serialize();
        let out2 = deploy_to_fm27_folder(&origin, &cfg2, &tmp_game).unwrap();
        assert_eq!(
            fs::read_to_string(out2.plugin_dir.join(FILE_LEVERS_CFG)).unwrap(),
            cfg2
        );
        assert!(!out2.plugin_dir.join("backup").exists());
        assert!(!out2.plugin_dir.join("levers.cfg.bak").exists());
        assert!(!out2.plugin_dir.join("levers.cfg.orig.bak").exists());

        // save_levers_in_place also overwrites cleanly without creating any .bak file
        save_levers_in_place(&tmp_game, &cfg1).unwrap();
        assert_eq!(
            fs::read_to_string(out2.plugin_dir.join(FILE_LEVERS_CFG)).unwrap(),
            cfg1
        );
        assert!(!out2.plugin_dir.join("backup").exists());
        assert!(!out2.plugin_dir.join("levers.cfg.bak").exists());
        assert!(!out2.plugin_dir.join("levers.cfg.orig.bak").exists());

        // Inspect confirms installed state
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

        // Deploy gracefully writes levers.cfg only and flags wrote_dlls = false
        let out = deploy_to_fm27_folder(&origin, &cfg, &tmp_game).unwrap();
        assert!(!out.wrote_dlls);
        assert!(!out.plugin_installed);
        assert_eq!(
            fs::read_to_string(out.plugin_dir.join(FILE_LEVERS_CFG)).unwrap(),
            cfg
        );

        // Package ZIP refuses to emit a broken archive without DLLs
        let err = package_mod_zip(&origin, &cfg, &tmp_zip).unwrap_err();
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
        // v2.2.0-era hook: knows `scope`, not `star_flair_*`.
        let old_hook = synthetic_pe(&V220_EXPORTS);
        fs::write(dest.join(FILE_NATIVE_DLL), &old_hook).unwrap();

        let mut star = LeverConfig::balanced();
        star.star_flair.mode = crate::model::StarFlairMode::PlanA;
        let star_text = star.serialize();
        let cfg_path = dest.join(FILE_LEVERS_CFG);
        assert_eq!(target_dir_missing_hook_features(&cfg_path, &star_text), vec![HookFeature::StarFlair]);
        // Balanced (no scope, no Star) needs nothing from the hook.
        assert!(target_dir_missing_hook_features(&cfg_path, &old_cfg).is_empty());

        // 1. Unbundled origin: the old on-disk hook stays, levers.cfg is refused.
        let empty_origin = tmp.join("empty_origin");
        fs::create_dir_all(&empty_origin).unwrap();
        let unbundled = ModAssetOrigin::External(empty_origin);
        let out = deploy_to_fm27_folder(&unbundled, &star_text, &game).unwrap();
        assert_eq!(out.hook_missing_features, vec![HookFeature::StarFlair]);
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), old_cfg);

        // 2. External origin that itself carries the old hook (DLL "up to date" with the origin):
        //    still refused, because the hook left in place is what reads levers.cfg.
        let old_origin = tmp.join("old_origin");
        let old_origin_plugin = old_origin.join("BepInEx").join("plugins").join(PLUGIN_DIR_NAME);
        fs::create_dir_all(&old_origin_plugin).unwrap();
        fs::write(old_origin_plugin.join(FILE_CSHARP_DLL), b"MZ_CS").unwrap();
        fs::write(old_origin_plugin.join(FILE_NATIVE_DLL), &old_hook).unwrap();
        let out = deploy_to_fm27_folder(&ModAssetOrigin::External(old_origin.clone()), &star_text, &game)
            .unwrap();
        assert_eq!(out.hook_missing_features, vec![HookFeature::StarFlair]);
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), old_cfg);

        // 3. Mode off but custom tier lines: the lines are in the file, so Star is still required.
        let mut tier_only = LeverConfig::balanced();
        tier_only.star_flair.t1.min_ca = 141;
        assert!(!tier_only.star_flair.is_enabled());
        let tier_text = tier_only.serialize();
        assert_eq!(required_hook_features(&tier_text), vec![HookFeature::StarFlair]);
        assert!(!deploy_to_fm27_folder(&unbundled, &tier_text, &game).unwrap().hook_missing_features.is_empty());

        // 4. Scope + Star next to a non-PE file: both refused (unreadable exports = none).
        fs::write(dest.join(FILE_NATIVE_DLL), b"MZ_garbage fm27_hook_star_players_gated").unwrap();
        let mut both = star.clone();
        both.scope = crate::model::MatchScope::WatchedOnly;
        assert_eq!(
            target_dir_missing_hook_features(&cfg_path, &both.serialize()),
            vec![HookFeature::MatchScope, HookFeature::StarFlair]
        );

        // 5. A v2.3.0 hook (all six exports) accepts it.
        fs::write(dest.join(FILE_NATIVE_DLL), synthetic_pe(&V230_EXPORTS)).unwrap();
        let out = deploy_to_fm27_folder(&unbundled, &both.serialize(), &game).unwrap();
        assert!(out.hook_missing_features.is_empty());
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), both.serialize());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn required_hook_features_reads_directives_not_comments() {
        assert!(required_hook_features("# scope watched_only\n# star_flair_mode plan_a\nremap 41 1 10 1 100\n").is_empty());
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
        assert!(!is_valid_fm27_dir(&ed));
        assert!(is_valid_fm27_dir(&game));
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

        // Pre-install an older DLL and mark it read-only to simulate a locked/unwritable existing DLL
        let existing_hook = dest_plugin.join(FILE_NATIVE_DLL);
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

        // Clear read-only before cleanup and rapid re-deploy check
        let mut perms2 = fs::metadata(&existing_hook).unwrap().permissions();
        perms2.set_readonly(false);
        fs::set_permissions(&existing_hook, perms2).unwrap();

        // Repeated deploys cleanly overwrite levers.cfg with zero backup/ directories or .bak files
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

        // 1. FM26 with fm.exe + fm_Data/app.info is rejected
        let fm26 = tmp.join("Football Manager 26");
        fs::create_dir_all(fm26.join("fm_Data")).unwrap();
        fs::write(fm26.join("fm.exe"), b"").unwrap();
        fs::write(
            fm26.join("fm_Data").join("app.info"),
            "Sports Interactive\nFootball Manager 26\n",
        )
        .unwrap();
        assert!(!is_valid_fm27_dir(&fm26));

        // 2. FM27 with custom folder name + fm_Data/app.info is accepted
        let fm27 = tmp.join("MyCustomGameDir");
        fs::create_dir_all(fm27.join("fm_Data")).unwrap();
        fs::write(fm27.join("fm.exe"), b"").unwrap();
        fs::write(
            fm27.join("fm_Data").join("app.info"),
            "Sports Interactive\nFootball Manager 27\n",
        )
        .unwrap();
        assert!(is_valid_fm27_dir(&fm27));

        // 3. Standalone winhttp.dll alone does NOT count as BepInEx 6 IL2CPP
        fs::write(fm27.join("winhttp.dll"), b"MZ").unwrap();
        assert!(!has_bepinex_il2cpp(&fm27));
        assert!(!inspect_fm27_dir(&fm27, Fm27DetectSource::Manual).has_bepinex);

        // 4. Adding BepInEx/core/BepInEx.Unity.IL2CPP.dll satisfies BepInEx 6 IL2CPP check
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
        // plan_b1 / plan_b2 are never shown by the GUI; the tier lines are custom.
        for mode in ["plan_b1", "plan_b2"] {
            let original = format!(
                "# hand written\n\
                 remap 41 1.0 10.0 1 100\n\
                 star_flair_mode {mode}\n\
                 star_flair_tier 1 140 6000 or 70 70 78 44 none\n\
                 star_flair_tier 2 150 7000 and 80 79 86 62 PMtt\n\
                 star_flair_tier 3 165 8000 and 86 84 96 88 PMtt,PMok,PMoo,PMro\n"
            );
            // Load exactly like the GUI does at startup / import.
            let loaded = LeverConfig::parse_strict(&original).expect("valid star_flair levers.cfg");

            // Edit things the GUI edits: switch preset, change one gap, toggle scope.
            let mut cfg = loaded.with_preset_rules(BuiltinPreset::Gentle50);
            let baseline = LeverConfig::from_preset(BuiltinPreset::Gentle50);
            cfg.set_gap_a(41, 1.3, 1, &baseline);
            cfg.scope = MatchScope::WatchedOnly;

            // Save path.
            let tmp = std::env::temp_dir().join(format!("fm27_tuner_star_roundtrip_{mode}"));
            let _ = fs::remove_dir_all(&tmp);
            let saved = export_levers_to_path(&tmp.join("levers.cfg"), &cfg.serialize()).unwrap();
            let saved_text = fs::read_to_string(&saved).unwrap();
            assert_eq!(star_lines(&saved_text), star_lines(&original), "save ({mode})");

            // Deploy path (no hook DLL on either side, so nothing gates the write).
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

        // Case 0: Direct export helper catches sibling pre-scope DLL only for WatchedOnly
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

        // Case 1: Unbundled origin over pre-scope on-disk DLL refuses to overwrite levers.cfg
        let out_unbundled =
            deploy_to_fm27_folder(&unbundled_origin, &watched_text, &tmp_game).unwrap();
        assert_eq!(out_unbundled.hook_missing_features, vec![HookFeature::MatchScope]);
        assert!(!out_unbundled.skipped_locked_dlls);
        assert_eq!(fs::read_to_string(&existing_cfg).unwrap(), old_cfg);

        // Case 2: Bundled/External build where pre-scope DLL is locked/read-only also refuses overwrite
        let mut perms = fs::metadata(&existing_hook).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&existing_hook, perms).unwrap();

        let origin = ModAssetOrigin::External(mock_root.clone());
        let out_locked = deploy_to_fm27_folder(&origin, &watched_text, &tmp_game).unwrap();
        assert_eq!(out_locked.hook_missing_features, vec![HookFeature::MatchScope]);
        assert!(out_locked.skipped_locked_dlls);
        assert_eq!(fs::read_to_string(&existing_cfg).unwrap(), old_cfg);

        // Case 3: Once DLL is unlocked and upgraded (or already carries the scope export), deploy succeeds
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
}
