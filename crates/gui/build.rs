use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const REQUIRED_EXPORT_MARKERS: [&str; 6] = [
    "fm27_hook_players_skipped_scope",
    "fm27_hook_star_players_gated",
    "fm27_hook_live_flair_boosts",
    "fm27_hook_hero_boosts",
    "fm27_panel_read_snapshot",
    "fm27_panel_apply_op",
];

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        for dir in versions.into_iter().rev() {
            let candidate = dir.join("x64").join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn validate_staged_hook_exports(hook_dll: &Path) {
    let hook_bytes = fs::read(hook_dll).unwrap_or_else(|e| {
        panic!("Failed to read staged native hook at {}: {e}", hook_dll.display())
    });
    for marker in REQUIRED_EXPORT_MARKERS {
        assert!(
            hook_bytes.windows(marker.len()).any(|w| w == marker.as_bytes()),
            "Staged {} is outdated (missing `{marker}` export). Rebuild crates/native-hook with the platform release script.",
            hook_dll.display()
        );
    }
}

fn generate_bundled_plugin_module(workspace_root: &Path, out_dir: &Path) {
    let target_root = env::var_os("CARGO_TARGET_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .map(|p| if p.is_absolute() { p } else { workspace_root.join(p) })
        .unwrap_or_else(|| workspace_root.join("target"));
    let stage_dir = target_root.join("plugin-stage");
    let plugin_dll = stage_dir.join("FM27EngineTuner.dll");
    let panel_dll = stage_dir.join("FM27EngineTuner.Panel.dll");
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let hook_dll = stage_dir.join(match target_os.as_str() {
        "macos" => "libfm27_engine_hook.dylib",
        "windows" => "fm27_engine_hook.dll",
        _ => "libfm27_engine_hook.so",
    });
    let readme_md = workspace_root.join("README.md");
    let license_txt = workspace_root.join("LICENSE");

    println!("cargo:rerun-if-env-changed=CARGO_TARGET_DIR");
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_BUNDLE_PLUGIN");
    println!("cargo:rerun-if-env-changed=FM27_REQUIRE_PANEL_DLL");
    println!("cargo:rerun-if-changed={}", plugin_dll.display());
    println!("cargo:rerun-if-changed={}", panel_dll.display());
    println!("cargo:rerun-if-changed={}", hook_dll.display());
    println!("cargo:rerun-if-changed=../../README.md");
    println!("cargo:rerun-if-changed=../../LICENSE");

    assert!(readme_md.is_file(), "Missing workspace README.md at {}", readme_md.display());
    assert!(license_txt.is_file(), "Missing workspace LICENSE at {}", license_txt.display());

    let require_bundle = env::var_os("CARGO_FEATURE_BUNDLE_PLUGIN").is_some();
    let require_panel = env::var_os("FM27_REQUIRE_PANEL_DLL").is_some_and(|v| v == "1");
    let plugin_exists = plugin_dll.is_file();
    let panel_exists = panel_dll.is_file() && (target_os != "macos" || require_panel);
    let hook_exists = hook_dll.is_file();
    let both_staged = plugin_exists && hook_exists;

    if require_bundle && !both_staged {
        panic!(
            "Feature `bundle-plugin` enabled, but staged plugin DLLs are missing under {} (loader: {}, hook: {}).",
            stage_dir.display(),
            plugin_exists,
            hook_exists
        );
    }
    if require_bundle && require_panel && !panel_exists {
        panic!(
            "FM27_REQUIRE_PANEL_DLL=1 is set, but {} is missing.",
            panel_dll.display()
        );
    }

    let (plugin_expr, panel_expr, hook_expr) = if require_bundle && both_staged {
        validate_staged_hook_exports(&hook_dll);
        let panel_s = if panel_exists {
            format!("Some(include_bytes!({:?}))", panel_dll.to_string_lossy())
        } else {
            "None".to_string()
        };
        (
            format!("Some(include_bytes!({:?}))", plugin_dll.to_string_lossy()),
            panel_s,
            format!("Some(include_bytes!({:?}))", hook_dll.to_string_lossy()),
        )
    } else {
        ("None".to_string(), "None".to_string(), "None".to_string())
    };

    let readme_expr = format!("include_bytes!({:?})", readme_md.to_string_lossy());
    let license_expr = format!("include_bytes!({:?})", license_txt.to_string_lossy());
    let generated = format!(
        "pub const BUNDLED_PLUGIN_DLL: Option<&[u8]> = {plugin_expr};\n\
         pub const BUNDLED_PANEL_DLL: Option<&[u8]> = {panel_expr};\n\
         pub const BUNDLED_HOOK_DLL: Option<&[u8]> = {hook_expr};\n\
         pub const BUNDLED_README_MD: &[u8] = {readme_expr};\n\
         pub const BUNDLED_LICENSE_TXT: &[u8] = {license_expr};\n"
    );
    let out_file = out_dir.join("bundled_plugin.rs");
    fs::write(&out_file, generated)
        .unwrap_or_else(|e| panic!("Failed to write {}: {e}", out_file.display()));
}

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/app.rc");
    println!("cargo:rerun-if-changed=../../assets/icons/app.ico");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("crates/gui must live two levels below workspace root")
        .to_path_buf();

    generate_bundled_plugin_module(&workspace_root, &out_dir);

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let icons_dir = workspace_root.join("assets").join("icons");
    let rc_path = icons_dir.join("app.rc");
    let res_path = out_dir.join("fm27-engine-tuner.res");
    let rc_exe = find_rc_exe().expect("Windows SDK rc.exe not found; cannot embed app.ico");

    let status = Command::new(&rc_exe)
        .current_dir(&icons_dir)
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .expect("failed to invoke rc.exe");
    assert!(status.success(), "rc.exe failed while compiling {}", rc_path.display());
    println!("cargo:rustc-link-arg-bin=fm27-engine-tuner={}", res_path.display());
}
