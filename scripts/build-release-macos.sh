#!/bin/bash
set -euo pipefail

if [[ $(uname -s) != Darwin || $(uname -m) != arm64 ]]; then
    echo 'Build this release on an Apple Silicon Mac.' >&2
    exit 1
fi
if (( $# > 1 )); then
    echo "Usage: $0 [VERSION]" >&2
    exit 2
fi

cd "$(dirname "$0")/.."
ROOT="$PWD"
DIST="$ROOT/dist"
export CARGO_TARGET_DIR="$ROOT/target"
STAGE="$CARGO_TARGET_DIR/plugin-stage"
TARGET=aarch64-apple-darwin
RELEASE="$CARGO_TARGET_DIR/$TARGET/release"
HOOK=libfm27_engine_hook.dylib
LOADER=FM27EngineTuner.dll
APP=fm27-engine-tuner-macos-arm64

VERSION=$(python3 - "${1:-}" <<'PY'
import json, pathlib, re, subprocess, sys

workspace = json.loads(subprocess.check_output(['cargo', 'metadata', '--no-deps', '--format-version', '1']))
versions = {p['name']: p['version'] for p in workspace['packages']}
version = sys.argv[1].strip().lstrip('vV') if sys.argv[1] else versions['fm27-engine-tuner']
for folder, source, project in [('plugin', 'Plugin.cs', 'FM27EngineTuner.Plugin.csproj'),
                                ('plugin-panel', 'PanelPlugin.cs', 'FM27EngineTuner.Panel.csproj')]:
    for name, pattern in [(source, r'\bPluginVersion\s*=\s*"([^"]+)"'), (project, r'<Version>([^<]+)</Version>')]:
        path = pathlib.Path(folder, name)
        match = re.search(pattern, path.read_text(encoding='utf-8'))
        if not match:
            raise SystemExit(f'Cannot read version in {path}')
        versions[str(path)] = match[1]
for name, actual in versions.items():
    if actual != version:
        raise SystemExit(f'Version mismatch: {name} is {actual}, expected {version}')
print(version)
PY
)

mkdir -p "$STAGE" "$DIST"
rm -f "${STAGE}/FM27EngineTuner.Panel.dll"
CARGO_ENCODED_RUSTFLAGS=$(python3 - "$HOME" "${CARGO_HOME:-$HOME/.cargo}" "${RUSTUP_HOME:-$HOME/.rustup}" "$ROOT" <<'PY'
import os, sys

flags = os.environ.get('CARGO_ENCODED_RUSTFLAGS') or '\x1f'.join(os.environ.get('RUSTFLAGS', '').split())
remaps = [f'--remap-path-prefix={path}={dest}' for path, dest in zip(sys.argv[1:], ('~', '.cargo', '.rustup', '.'))]
print('\x1f'.join(filter(None, [flags, *remaps])))
PY
)
export CARGO_ENCODED_RUSTFLAGS
CC_PREFIX_FLAGS="-ffile-prefix-map=${HOME}=~ -ffile-prefix-map=${CARGO_HOME:-$HOME/.cargo}=.cargo -ffile-prefix-map=${ROOT}=."
export CFLAGS="${CFLAGS:+$CFLAGS }${CC_PREFIX_FLAGS}"
export CXXFLAGS="${CXXFLAGS:+$CXXFLAGS }${CC_PREFIX_FLAGS}"
export OBJCFLAGS="${OBJCFLAGS:+$OBJCFLAGS }${CC_PREFIX_FLAGS}"
dotnet build plugin/FM27EngineTuner.Plugin.csproj -c Release
cp "plugin/bin/Release/net6.0/$LOADER" "$STAGE/"
cargo build -p fm27-engine-hook --release --target "$TARGET"
cp "$RELEASE/$HOOK" "$STAGE/"
cargo build -p fm27-engine-tuner --release --target "$TARGET" --features bundle-plugin
cargo test -p fm27-engine-tuner --features bundle-plugin

cp "$RELEASE/fm27-engine-tuner" "$DIST/$APP"
python3 - "$DIST/$APP" "$STAGE/$HOOK" <<'PY'
import os, pathlib, sys

home = os.environ['HOME']
is_ephemeral_ci_runner = (os.environ.get('GITHUB_ACTIONS') == 'true' and home == '/Users/runner')
for path in map(pathlib.Path, sys.argv[1:]):
    data = path.read_bytes()
    hits = []
    for encoding in ('utf-8', 'utf-16le'):
        needle = home.encode(encoding)
        start = 0
        while True:
            idx = data.find(needle, start)
            if idx == -1:
                break
            snippet = data[max(0, idx - 16):idx + len(needle) + 80].decode(encoding, errors='replace')
            hits.append((encoding, snippet))
            start = idx + len(needle)
            if len(hits) >= 5:
                break
    if hits:
        # Upstream gpui 0.2.2 compiles macOS Metal shaders via `xcrun metal -gline-tables-only -include $OUT_DIR/scene.h`,
        # which embeds the build directory inside the opaque MTLB bitcode blob. On GitHub's ephemeral `/Users/runner`
        # runner this contains no personal username; on local developer machines we still hard-fail on any $HOME leak.
        if is_ephemeral_ci_runner and path.name.startswith('fm27-engine-tuner-macos'):
            print(f'Note: ignoring ephemeral CI runner path ({home}) embedded by upstream Metal shader bitcode in {path.name} ({len(hits)}+ match(es))')
            for enc, snip in hits[:3]:
                print(f'  [{enc}] {snip!r}')
        else:
            for enc, snip in hits[:3]:
                print(f'  [{enc}] {snip!r}', file=sys.stderr)
            raise SystemExit(f'Privacy check failed: local home directory found in {path.name}')
PY

ZIP="FM27EngineTuner-v${VERSION}-macos-arm64.zip"
python3 - "$STAGE" "$DIST/$ZIP" "$LOADER" "$HOOK" <<'PY'
import pathlib, re, sys, zipfile

stage = pathlib.Path(sys.argv[1])
source = pathlib.Path('crates/core/src/presets.rs').read_text(encoding='utf-8')
match = re.search(r'pub\s+const\s+DEFAULT_BALANCED_CFG\s*:\s*&str\s*=\s*r#"(.*?)"#;', source, re.S)
if not match or not all(re.search(rf'^{key}\s+', match[1], re.M) for key in ('mix', 'remap')):
    raise SystemExit('Missing or malformed DEFAULT_BALANCED_CFG')
(stage / 'levers.cfg').write_text(match[1].rstrip('\n') + '\n', encoding='utf-8')
with zipfile.ZipFile(sys.argv[2], 'w', compression=zipfile.ZIP_DEFLATED) as archive:
    for name in [*sys.argv[3:], 'levers.cfg']:
        archive.write(stage / name, f'BepInEx/plugins/FM27EngineTuner/{name}')
    for name in ['README.md', 'LICENSE']:
        archive.write(name)
PY

(cd "$DIST" && shasum -a 256 "$APP" "$ZIP" > SHA256SUMS-macos.txt)
printf 'Built dist/%s and dist/%s\n' "$APP" "$ZIP"
