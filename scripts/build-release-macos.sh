#!/bin/bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
STAGE="${ROOT}/target/plugin-stage"
DIST="${ROOT}/dist"

if [[ "$(uname -s)" != "Darwin" || "$(uname -m)" != "arm64" ]]; then
    echo "Build this macOS release on Apple Silicon." >&2
    exit 1
fi
mkdir -p "${STAGE}" "${DIST}"
dotnet publish "${ROOT}/plugin/FM27EngineTuner.Plugin.csproj" -c Release -o "${STAGE}"
cargo build --manifest-path "${ROOT}/Cargo.toml" -p fm27-engine-hook --release --target aarch64-apple-darwin
cp "${ROOT}/target/aarch64-apple-darwin/release/libfm27_engine_hook.dylib" "${STAGE}/libfm27_engine_hook.dylib"
cargo build --manifest-path "${ROOT}/Cargo.toml" -p fm27-engine-tuner --release --features bundle-plugin

APP="${ROOT}/target/release/fm27-engine-tuner"
VERSION="${1:-$(sed -n 's/^version = "\([^"]*\)"/\1/p' "${ROOT}/crates/gui/Cargo.toml" | head -1)}"
VERSION="${VERSION#v}"
ZIP="${DIST}/FM27EngineTuner-v${VERSION}-macos-arm64.zip"
CFG="${STAGE}/levers.cfg"
python3 - "${ROOT}/crates/core/src/presets.rs" "${CFG}" <<'PY'
import pathlib, re, sys
source = pathlib.Path(sys.argv[1]).read_text()
match = re.search(r'pub const DEFAULT_BALANCED_CFG: &str = r#"(.*?)"#;', source, re.S)
if not match:
    raise SystemExit("Could not extract the default Balanced config")
pathlib.Path(sys.argv[2]).write_text(match.group(1), encoding="utf-8")
PY

cp "${APP}" "${DIST}/fm27-engine-tuner-macos-arm64"
cp "${ROOT}/README.md" "${ROOT}/LICENSE" "${STAGE}/"
rm -f "${ZIP}"
(cd "${STAGE}" && zip -q -r "${ZIP}" FM27EngineTuner.dll libfm27_engine_hook.dylib levers.cfg README.md LICENSE)
(cd "${DIST}" && shasum -a 256 fm27-engine-tuner-macos-arm64 "$(basename "${ZIP}")" > SHA256SUMS-macos.txt)
echo "Built ${DIST}/fm27-engine-tuner-macos-arm64"
echo "Built ${ZIP}"
